//! Import/call graph modals, node-link canvas, and the graph list bodies.

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

/// The height of the picked node's row over the map: its name, its place
/// and Open.
const PICKED_ROW_H: f32 = 28.0;

/// The room between the graph dialog's header controls.
const HEADER_GAP: f32 = 4.0;

/// How wide the map's search is with room: its field with, inside it, the
/// room of its two steps (`graph_search_field`).
const GRAPH_SEARCH_W: f32 = GRAPH_FIELD_W + 2.0 * SEARCH_STEP_W + SEARCH_COUNT_GAP;
/// A graph's find field: its width with room, the least it is squeezed to
/// before the header takes a second line, and its height — the sidebar's
/// fields' (`sidebar::search_box`), as every field atop a view or in a
/// header is.
const GRAPH_FIELD_W: f32 = 240.0;
const GRAPH_FIELD_MIN_W: f32 = 150.0;
const GRAPH_FIELD_H: f32 = 30.0;
/// One of the search's two steps (`chrome::STEP_W`: the two stand as one
/// pair), the room between their count and the pair (the Find bar's, over
/// the code: the same three, the same way apart), and the room round them
/// inside the field: as much to its edge beside them as over and under
/// them.
const SEARCH_STEP_W: f32 = super::chrome::STEP_W;
const SEARCH_COUNT_GAP: f32 = 6.0;
const SEARCH_STEP_INSET: f32 = 3.0;
const SEARCH_STEP_H: f32 = GRAPH_FIELD_H - 2.0 - 2.0 * SEARCH_STEP_INSET;

/// How a graph dialog shows the node picked on its map.
pub(crate) enum PickShown<'a> {
    /// In a row over the map: what it is, where, and Open. Its place is
    /// kept whether a node is picked or not.
    Row(Option<Element<'a, Message>>),
    /// In a panel over the map's right side, while one is picked
    /// ([`node_panel`]).
    Side(Option<Element<'a, Message>>),
}

/// Modal frame shared by the project-graph overlays: a titled panel with a
/// List/Map toggle, over a dismissable backdrop.
#[allow(clippy::too_many_arguments)]
pub(crate) fn graph_modal_frame<'a>(
    title: &'a str,
    which: Option<(Element<'a, Message>, f32)>,
    beside: Option<(Element<'a, Message>, f32)>,
    graph_mode: bool,
    tables: bool,
    graph_3d: bool,
    graph_spin: bool,
    graph_heat: bool,
    extra: Option<(Element<'a, Message>, f32)>,
    search: Option<(Element<'a, Message>, f32)>,
    languages: Option<Element<'a, Message>>,
    picked: PickShown<'a>,
    (on, window): (Option<iced::window::Id>, iced::Size),
    body: Element<'a, Message>,
) -> Element<'a, Message> {
    // As large as the window allows, an edge of it left round — it was
    // 760 × 640 in any window, a big map squeezed into the middle of a big
    // screen — and never smaller than that where the window has room.
    let width = (window.width - 2.0 * GRAPH_MODAL_EDGE)
        .min(GRAPH_MODAL_MAX_W)
        .max(GRAPH_MODAL_W.min(window.width - 2.0 * MODAL_MARGIN));
    let height = (window.height - 2.0 * GRAPH_MODAL_EDGE)
        .max(GRAPH_MODAL_MAX_H.min(window.height - 2.0 * MODAL_MARGIN));
    // Header actions are the page actions' icons (`icon_action`), each
    // named on hover: 16 px in a wider button, they stood out of the page's
    // and the panels' one size.
    let icon_btn = |g: Glyph, tip: &'static str, msg: Message| -> Element<'a, Message> {
        super::toolbar::icon_action(g, tip, Some(msg))
    };
    // Two choices side by side, the one in effect raised, as the Docs' and
    // Settings' are (`form::segmented_across`): what each is, in words —
    // shapes for 2D and the map read as ◇ and ▽. Two accent-lit buttons
    // read as two toggles, not one choice.
    let pair = |a: (String, bool), b: (String, bool), msg: Message| -> Element<'a, Message> {
        let width = switch_w(&a.0, &b.0);
        container(super::form::segmented_across([
            (a.0, a.1, msg.clone()),
            (b.0, b.1, msg),
        ]))
        .width(width)
        .into()
    };
    // The map's own controls: a spin start/stop (3D only), back to where
    // the map starts (its zoom, its pan, its turn), the 2D/3D projection,
    // and Heat. Each icon shows the action / the mode it switches to.
    let mut map_controls: Vec<Element<'a, Message>> = Vec::new();
    // A map of tables lies flat, and its cards are no files to heat: what
    // turns a map and what colours it keep their places over it, faded
    // and unpressed, as any control that can do nothing now. Left out,
    // the header of that one graph had room on its first line for the
    // search the others' set on a second, at the dialog's other side —
    // from one graph to the next the field was gone from where it stood.
    let flat = !graph_3d || tables;
    // In 2D its place is kept, empty: gone, the controls after it moved
    // 36 px — "Find in the Graph" jumped under the pointer at each switch.
    // Over a list too, where it is the room between the search and the
    // one icon after it: without it that icon stood against the field,
    // which has 32 px after it over the map. (Kept after the icons
    // instead, beside the switch to 3D, it was a hole between them and
    // the switches.)
    if flat || !graph_mode {
        map_controls.push(space().width(Length::Fixed(ICON_W)).into());
    }
    if graph_mode && !flat {
        map_controls.push(if graph_spin {
            icon_btn(
                Glyph::Pause,
                tr!("Stop Spinning"),
                Message::Graph(GraphMsg::ToggleSpin),
            )
        } else {
            icon_btn(
                Glyph::Play,
                tr!("Spin"),
                Message::Graph(GraphMsg::ToggleSpin),
            )
        });
    }
    if graph_mode {
        map_controls.push(icon_btn(
            Glyph::Recenter,
            tr!("Fit to View"),
            Message::Graph(GraphMsg::FitView),
        ));
    }
    // Which languages are shown ([`languages_filter`]): an icon beside
    // Fit to View's, the two the header's icons, against the switches as
    // it is. Over a list, which it narrows as it does the map, the one
    // control before the switch.
    let languages_w = match languages {
        Some(languages) => {
            map_controls.push(languages);
            ICON_W + HEADER_GAP
        }
        None => 0.0,
    };
    if graph_mode {
        map_controls.push(if tables {
            container(super::form::segmented_across_off([
                ("2D".to_string(), true),
                ("3D".to_string(), false),
            ]))
            .width(switch_w("2D", "3D"))
            .into()
        } else {
            pair(
                ("2D".to_string(), !graph_3d),
                ("3D".to_string(), graph_3d),
                Message::Graph(GraphMsg::Toggle3D),
            )
        });
        let heat = graph_heat && !tables;
        // Heat: colour by how often each file changed, instead of by language.
        // A toggle: its word the same either way — a dot added after it
        // widened the button, and moved those beside it. Set as the
        // switches beside it are, one segment in their trough, raised
        // while on: an outlined button a size shorter stood between them.
        // Its word's box is the segment's width, its face centred in it,
        // so on (the medium face) and off it takes the same room.
        let toggle = container(
            button(
                container(
                    text(tr!("Heat"))
                        .size(ts::SMALL)
                        .font(if heat {
                            crate::fonts::UI_MEDIUM
                        } else {
                            crate::fonts::UI
                        })
                        .width(Fill)
                        .align_x(iced::alignment::Horizontal::Center),
                )
                .center_y(Fill),
            )
            .style(move |theme: &iced::Theme, status| {
                if tables {
                    theme::segment_off(false, super::toolbar::DISABLED_OPACITY)(theme, status)
                } else {
                    theme::segment(heat)(theme, status)
                }
            })
            .padding(0)
            .width(Fill)
            .height(Length::Fixed(super::form::ACROSS_SIDE_H))
            .on_press_maybe(
                (!tables)
                    .then(|| super::heard::said(tr!("Heat"), Message::Graph(GraphMsg::ToggleHeat))),
            ),
        )
        .padding(2)
        .width(heat_w())
        .style(theme::trough);
        map_controls.push(if tables {
            toggle.into()
        } else {
            chrome_tip(
                toggle,
                if heat {
                    tr!("Color by Language")
                } else {
                    tr!("Color by Change Frequency (Commits in the Recent History)")
                },
                None,
            )
        });
    }
    // What leaves the dialog, and the List it switches to, are always
    // placed, at the right: in French at 1100 px the row ran past the
    // dialog's edge and took List and Close with it.
    let fixed = row![
        pair(
            (tr!("Graph").to_string(), graph_mode),
            (tr!("List").to_string(), !graph_mode),
            Message::Graph(GraphMsg::OverlayViewToggle),
        ),
        super::chrome::close_button(Message::Graph(GraphMsg::CloseOverlay)),
    ]
    .spacing(HEADER_GAP)
    .align_y(iced::Center);
    // What the header's one line has room for, in the words of the
    // language spoken. The search gives first: its field is squeezed, down
    // to `GRAPH_FIELD_MIN_W`, before the map's controls and it go on a
    // line of their own under the title — where the chips beside the
    // title sent them in a window that had held them all. And what stands
    // beside the title goes where the title's own line has no room for it
    // and the control beside it: over a list, on a line of their own —
    // a list's counts are said nowhere else — and from over a map, whose
    // room they would take.
    let inner = width - 2.0 * MODAL_PAD;
    let title_w = super::steady::width_of(title, ts::HEADING, crate::fonts::UI);
    let fixed_w = switch_w(tr!("Graph"), tr!("List")) + HEADER_GAP + super::chrome::CLOSE_SIDE;
    let extra_w = extra.as_ref().map_or(0.0, |(_, w)| w + HEADER_GAP);
    let which_w = which
        .as_ref()
        .map_or(0.0, |(_, w)| WHICH_LEAD + w + HEADER_GAP);
    let (beside, under) = match beside {
        Some((chips, w))
            if title_w + which_w + CHIPS_LEAD + w + extra_w + fixed_w + 3.0 * HEADER_GAP
                <= inner =>
        {
            (Some((chips, CHIPS_LEAD + w)), None)
        }
        Some((chips, _)) if !graph_mode => (None, Some(chips)),
        _ => (None, None),
    };
    let lead_w = title_w + which_w + beside.as_ref().map_or(0.0, |(_, w)| w + HEADER_GAP) + extra_w;
    let controls_w = languages_w
        + if graph_mode {
            // Spin (or its room), Fit to view, 2D/3D and Heat.
            2.0 * (ICON_W + HEADER_GAP) + switch_w("2D", "3D") + heat_w() + 2.0 * HEADER_GAP
        } else {
            // The room kept after the search.
            ICON_W + HEADER_GAP
        };
    // The room left for the search on the title's line.
    let search_room = inner - (lead_w + controls_w + fixed_w + 3.0 * HEADER_GAP);
    let squeeze = GRAPH_FIELD_W - GRAPH_FIELD_MIN_W;
    let one_line = match &search {
        Some((_, w)) => search_room >= w - squeeze,
        None => search_room >= 0.0,
    };
    // Titled at a page's size, as Weak Spots' and the Overview's are: a
    // size under theirs, it read as a part of a page, not one.
    let mut lead = row![text(title).size(ts::HEADING).color(theme::fg())]
        .spacing(HEADER_GAP)
        .align_y(iced::Center);
    // Which of several graphs the dialog shows, where it shows one of
    // several: beside the title it is a part of — "Project Graphs", then
    // which — and before what is counted of that one. Among the map's
    // controls, at the header's other end, it moved with them from the
    // map to the list, and stood against the search as a second field.
    let after_which = which.is_some();
    if let Some((which, _)) = which {
        lead = lead.push(container(which).padding(Padding {
            left: WHICH_LEAD,
            ..Padding::ZERO
        }));
    }
    // What stands beside the title — what the map draws, or the list
    // holds — is on its edge, before the room the controls are pushed
    // right by. Its words on the title's baseline: set on the middle of
    // its line, as a row sets them, small words ride high beside large
    // ones — the chips stood 3 over the title's baseline, and read as
    // out of line with it. A row centres what it holds, so twice that
    // over them moves them down by it.
    // After a picker they are on its middle, as it is on the row's: beside
    // a well, chips set lower than it read as having slipped.
    if let Some((chips, _)) = beside {
        // Less what a chip already sets its words under its own middle.
        let pad = theme::chip_pad(0.0);
        let drop = if after_which {
            0.0
        } else {
            super::steady::baseline_drop(ts::HEADING, ts::CAPTION) - (pad.top - pad.bottom) / 2.0
        };
        lead = lead.push(container(chips).padding(Padding {
            left: CHIPS_LEAD,
            top: 2.0 * drop,
            ..Padding::ZERO
        }));
    }
    lead = lead.push(space().width(Fill));
    if let Some((extra, _)) = extra {
        lead = lead.push(extra);
    }
    let mut second = None;
    if one_line {
        if let Some((search, w)) = search {
            lead = lead.push(container(search).width(w.min(search_room)));
        }
        for control in map_controls {
            lead = lead.push(control);
        }
    } else if search.is_some() || !map_controls.is_empty() {
        // Under the title: the search at its own width on the line's left,
        // the map's controls on its right.
        let mut line = row![].spacing(HEADER_GAP).align_y(iced::Center);
        if let Some((search, w)) = search {
            let room = (inner - controls_w - HEADER_GAP).max(0.0);
            line = line.push(container(search).width(w.min(room)));
        }
        line = line.push(space().width(Fill));
        for control in map_controls {
            line = line.push(control);
        }
        second = Some(line);
    }
    let header = column![
        row![container(lead).width(Fill).clip(true), fixed]
            .spacing(HEADER_GAP)
            .align_y(iced::Center)
    ]
    .push(second)
    .spacing(8);
    let mut parts = column![header].spacing(12).push(under);
    // The map with what is said of its picked node — a row over it, or a
    // panel over its right side — under one roof whichever it is: a slot
    // for the row, then the map and what stands over it. The map is then
    // the same widget, in the same place among the others, with a node
    // picked or none and in a window of any width; set alone in one case
    // and inside a row in another, it began again — its camera, its turn
    // and where its nodes had settled lost — at every click that picked a
    // node or put one down.
    let on_map = |row: Option<Element<'a, Message>>,
                  body: Element<'a, Message>,
                  over: Element<'a, Message>|
     -> Element<'a, Message> {
        // A slot with no row in it shrinks to nothing rather than being
        // set to a height of 0: a column leaves out a child of no height,
        // and the map would be its first child here and its second there.
        let (slot, gap) = if row.is_some() {
            (iced::Length::Fixed(PICKED_ROW_H), 12.0)
        } else {
            (iced::Length::Shrink, 0.0)
        };
        column![
            container(row.unwrap_or_else(|| space().into()))
                .height(slot)
                .align_y(iced::Center),
            iced::widget::stack![body, over],
        ]
        .spacing(gap)
        .into()
    };
    let body = match picked {
        // On the map, the picked node's row has its place whether a node
        // is picked or not: coming as one was clicked, it pushed the map
        // down and every node moved from under the pointer.
        PickShown::Row(picked) if graph_mode => on_map(
            Some(picked.unwrap_or_else(|| space().into())),
            body,
            space().into(),
        ),
        PickShown::Row(picked) => {
            if let Some(picked) = picked {
                parts = parts.push(picked);
            }
            body
        }
        // Over the map's right side, which keeps its size and its place:
        // beside it, the panel took its room from the map.
        PickShown::Side(side) => {
            let over: Element<'a, Message> = match side {
                // Its own ground under the pointer: a click on its words
                // is not one on the map under them.
                Some(side) => container(iced::widget::opaque(side))
                    .align_right(Fill)
                    .height(Fill)
                    .into(),
                None => space().into(),
            };
            on_map(None, body, over)
        }
    };
    let panel = container(parts.push(body))
        .width(width)
        .max_height(height)
        .padding(MODAL_PAD)
        .style(theme::modal_panel);
    let panel = super::seen::seen(on, super::seen::What::Graph, panel);

    modal(
        panel,
        Placement::Center,
        Backdrop::Dim(Some(Message::Graph(GraphMsg::CloseOverlay))),
    )
}

/// How wide an icon action of the graph dialog's header is
/// (`toolbar::icon_action`).
const ICON_W: f32 = 24.0;

/// The room between a graph dialog's title and the picker of which graph
/// it shows, more than the header's own gap: the chips' lead after it.
const WHICH_LEAD: f32 = CHIPS_LEAD;

/// The room either side of a label in one of the header's two-way
/// switches, in its half.
const SWITCH_PAD_X: f32 = 10.0;

/// How wide one of the header's two-way switches is: two halves, each as
/// wide as the wider label needs (the chosen one's medium face), in the
/// trough's 2 a side and with its 2 between them.
fn switch_w(a: &str, b: &str) -> f32 {
    let label = |s: &str| super::steady::width_of(s, ts::SMALL, crate::fonts::UI_MEDIUM);
    2.0 * (label(a).max(label(b)) + 2.0 * SWITCH_PAD_X) + 2.0 + 2.0 * 2.0
}

/// How wide Heat is: one half of a switch ([`switch_w`]) for its word, in
/// the trough's 2 a side — as wide on as off.
fn heat_w() -> f32 {
    super::steady::width_of(tr!("Heat"), ts::SMALL, crate::fonts::UI_MEDIUM)
        + 2.0 * SWITCH_PAD_X
        + 2.0 * 2.0
}

/// A project graph's title, in English: titled as the strip, the menu and
/// the command bar name what opens it — and as voice puts it away ("close
/// the call graph").
pub(crate) fn graph_title(overlay: crate::Overlay) -> &'static str {
    match overlay {
        crate::Overlay::ProjectImports => tr_noop!("Import Graph"),
        crate::Overlay::ProjectCalls => tr_noop!("Call Graph"),
        crate::Overlay::ProjectTypes => tr_noop!("Type Graph"),
        crate::Overlay::ProjectMaps => tr_noop!("Project Graphs"),
    }
}

pub(crate) fn project_graph_modal(app: &App, overlay: crate::Overlay) -> Element<'_, Message> {
    // Its list's rows counted from 1, as voice picks them.
    super::heard::list();
    let title = crate::i18n::lookup(graph_title(overlay));
    let extra: Option<Element<'_, Message>> = match overlay {
        // A button stood here to have its calls checked with the language
        // server, and then "LSP-precise" in its place: they are checked
        // unasked (`App::check_calls_unasked`), and nothing says so. What
        // it draws is beside its title (`count_chips`).
        crate::Overlay::ProjectCalls => None,
        crate::Overlay::ProjectImports => None,
        // Beside a graph drawn from the last index while the next is
        // built, the mark of work under way: with none yet, the page says
        // so in its middle (`nothing_in`).
        crate::Overlay::ProjectTypes => {
            (app.docs_loading() && !app.proj.type_graph.is_empty()).then(super::meter::working)
        }
        crate::Overlay::ProjectMaps => None,
    };
    let which = (overlay == crate::Overlay::ProjectMaps)
        .then(|| map_picker(app))
        .flatten()
        .map(|picker| (picker, map_picker_w(app)));
    let body = if app.graph_mode {
        graph_map_view(app)
    } else {
        match overlay {
            crate::Overlay::ProjectImports => project_imports_body(app),
            crate::Overlay::ProjectCalls => project_calls_body(app),
            crate::Overlay::ProjectTypes => project_types_body(app),
            crate::Overlay::ProjectMaps => project_maps_body(app),
        }
    };
    // Over the graph or list shown in its place: what became of the graph
    // picked last, in either view.
    let body = match hidden_graph_note(app).filter(|_| overlay == crate::Overlay::ProjectMaps) {
        Some(note) => column![container(note).padding([6, 8]), body].into(),
        None => body,
    };
    // The node picked: what it is and where, and the way into it — with
    // what it is linked with, in a panel beside the map, where the window
    // has room for both; else in a row over the map.
    let pick = app.proj.graph_pick.as_ref().filter(|_| app.graph_mode);
    let picked = if node_panel_fits(app) {
        PickShown::Side(pick.and_then(|pick| node_panel(app, overlay, pick)))
    } else {
        PickShown::Row(pick.map(|pick| picked_row(app, overlay, pick)))
    };
    // What the map draws, or the list holds, beside its title.
    let counts = if app.graph_mode {
        match overlay {
            crate::Overlay::ProjectImports => imports_drawn(app),
            crate::Overlay::ProjectTypes => types_drawn(app),
            crate::Overlay::ProjectMaps => maps_drawn(app),
            crate::Overlay::ProjectCalls => calls_drawn(app).map(CallsDrawn::counts),
        }
    } else {
        listed(app, overlay).map(|said| said.into_iter().map(Count::of).collect())
    };
    let beside = counts.map(count_chips);
    // Over the map, and over a list whose rows it finds.
    let search = (app.graph_mode || list_is_searched(overlay)).then(|| graph_search_field(app));
    let extra = extra.map(|extra| (extra, graph_extra_w(app, overlay)));
    let tables = overlay == crate::Overlay::ProjectMaps
        && app
            .selected_map_index()
            .and_then(|at| app.proj.maps.get(at))
            .is_some_and(super::schema::is_tables);
    graph_modal_frame(
        title,
        which,
        beside,
        app.graph_mode,
        tables,
        app.graph_3d,
        app.graph_spin,
        app.graph_heat,
        extra,
        search,
        Some(languages_filter(app)),
        picked,
        (
            app.main_window,
            iced::Size::new(app.window_width, app.window_height),
        ),
        body,
    )
}

/// Where the node `pick` names is, as every list says it: its file from
/// the project's root, and — a function's — its line. A file's own node
/// is in its folder: its name is the node's. A project graph's node is at
/// its line too, but for one that is its file (a module, at its top).
fn pick_place(app: &App, overlay: crate::Overlay, pick: &crate::app::model::GraphPick) -> String {
    if overlay == crate::Overlay::ProjectImports {
        return folder_of(app, &pick.file);
    }
    let place = app
        .proj
        .project
        .as_ref()
        .and_then(|p| pick.file.strip_prefix(&p.root).ok())
        .map(|rel| rel.display().to_string())
        .unwrap_or_default();
    let line = app
        .proj
        .graph_layout
        .as_ref()
        .filter(|_| !place.is_empty())
        .and_then(|layout| layout.nodes.get(pick.node))
        .map(|node| node.line)
        .filter(|&line| match overlay {
            crate::Overlay::ProjectCalls => true,
            crate::Overlay::ProjectMaps => line > 1,
            _ => false,
        });
    match line {
        Some(line) => format!("{place}:{line}"),
        None => place,
    }
}

/// The picked node in a row over the map: what it is, where, and Open.
fn picked_row<'a>(
    app: &'a App,
    overlay: crate::Overlay,
    pick: &'a crate::app::model::GraphPick,
) -> Element<'a, Message> {
    row![
        text(pick.label.as_str())
            .size(ts::BASE)
            .color(theme::fg())
            .wrapping(iced::widget::text::Wrapping::None),
        container(
            text(pick_place(app, overlay, pick))
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(iced::widget::text::Wrapping::None)
        )
        .width(Fill)
        .clip(true),
        button(text(tr!("Open")).size(ts::SMALL))
            .style(theme::primary_button)
            .padding([3, 12])
            // One that opens nothing keeps its Open, unpressed.
            .on_press_maybe(
                pick.open
                    .as_deref()
                    .map(|open| super::heard::said(tr!("Open"), open.clone()))
            ),
    ]
    .spacing(10)
    .align_y(iced::Center)
    .into()
}

/// The room between the map and the picked node's panel, as between the
/// Architecture's diagram and its panel.
/// How much of the map's right side the picked node's panel stands over.
const NODE_PANEL_COVER: f32 = super::archpage::PANEL_W;
/// The room a row of the panel has for its words: the panel
/// ([`super::archpage::PANEL_W`]) less its frame's line and padding and
/// the row's own.
const NODE_PANEL_TEXT_W: f32 = super::archpage::PANEL_W
    - 2.0 * (1.0 + super::archpage::PANEL_PAD_X + super::archpage::ROW_PAD as f32);
/// Back and Forward at the panel's head: each mark's size and the room
/// round it — as tall as the title's line — the gap between the two, and
/// how wide they stand together.
const NODE_STEP_ICON: f32 = 14.0;
const NODE_STEP_PAD: [f32; 2] = [3.0, 5.0];
const NODE_STEP_GAP: f32 = 2.0;
const NODE_STEPS_W: f32 = 2.0 * (NODE_STEP_ICON + 2.0 * NODE_STEP_PAD[1]) + NODE_STEP_GAP;
/// A linked row's dot, and the room after it and between its name and its
/// place.
const LINKED_DOT: f32 = 6.0;
const LINKED_GAP: f32 = 8.0;
/// The least room a row's place is said in, after its name: in less, the
/// name alone.
const LINKED_PLACE_MIN_W: f32 = 56.0;
/// Between a link's name and the reason under it.
const LINKED_WHY_GAP: f32 = 2.0;
/// The most of a node's links one of the panel's lists names: the rest
/// are counted under it.
const NODE_LINKS_MOST: usize = 200;

/// Whether a picked node is shown in a panel beside the map
/// ([`node_panel`]): on a map of nodes — a schema's tables are cards that
/// say their own — in a window wide enough for the map and it, as the
/// reader's right panel asks ([`super::panes::RIGHT_PANEL_MIN_WINDOW_W`]).
/// Else it is named in a row over the map.
pub(crate) fn node_panel_fits(app: &App) -> bool {
    let tables = app.proj.overlay == Some(crate::Overlay::ProjectMaps)
        && app
            .selected_map_index()
            .and_then(|at| app.proj.maps.get(at))
            .is_some_and(super::schema::is_tables);
    app.graph_mode && !tables && app.window_width >= super::panes::RIGHT_PANEL_MIN_WINDOW_W
}

/// Something a picked node is linked with: a function that calls it, a
/// file it imports.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Linked {
    pub name: String,
    /// Where it is, as a list says it.
    pub place: String,
    /// Its node on the map, where the map draws it: a map of a part of
    /// the project (`App::calls_graph_layout`) leaves functions out.
    pub node: Option<usize>,
    /// Where it opens: a line of its file, or 0 for the file as the reader
    /// left it.
    pub file: std::path::PathBuf,
    pub line: usize,
    /// What it is to Explain All, where it is a function: what the reason
    /// for a call to or from it is kept by ([`call_why`]).
    pub explained: Option<crate::explain::Node>,
    /// What the import between it and the picked file takes, where the
    /// import's own text says ([`import_taken`]).
    pub takes: Option<String>,
    /// Why a project graph's arrow between it and the picked node is
    /// there, where Explain All wrote a reason for the arrow itself
    /// ([`map_links`]): `derive Debug` leads to no code of the project's
    /// that a row could say anything of.
    pub why: Option<String>,
}

/// What a picked node is linked with: what leads to it (its callers, the
/// files that import it), and what it leads to.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct NodeLinks {
    pub from: Vec<Linked>,
    pub to: Vec<Linked>,
    /// The files a picked file is in an import cycle with: the others its
    /// ring on the map is drawn for.
    pub cycle: Vec<Linked>,
    /// A picked type's subtypes and bases, each list under its own heading,
    /// in the panel's order ([`type_links`]): what it inherits is not what
    /// it uses, and the one list said both. None for another node.
    pub kin: Vec<(Kin, Vec<Linked>)>,
    /// What kind of type a picked type is, as its code writes it (`struct`,
    /// `trait`).
    pub kind: Option<String>,
    /// What a picked type's doc comment says it is ([`TypeNode::about`]):
    /// said at the panel's top until Explain All has said.
    ///
    /// [`TypeNode::about`]: crate::typegraph::TypeNode::about
    pub doc: Option<String>,
    /// What the node is to Explain All — a function, a file — where it is
    /// either: what its summary is kept under ([`node_about`]).
    pub explained: Option<crate::explain::Node>,
    /// A project graph's own name for its node, where the map's label is
    /// that and more: of two of a name, the map says each with what tells
    /// it from the other (`Layout (web/app/Layout.jsx)`), which the panel
    /// says as the node's place.
    pub name: Option<String>,
    /// What a project graph's own reader says of its node, a fact a line
    /// (`MapNode::detail`: a supervisor's strategy, a component's props),
    /// in the reader's language: under what Explain All says it does,
    /// quieter. None for a node of another graph.
    pub said: Option<String>,
}

/// How a type is kin to those of one list of its panel: what the list is
/// headed. A type implements a trait or an interface and extends anything
/// else, as its language says it — a struct under "Extends" with the
/// traits it implements read as a subclass of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kin {
    ExtendedBy,
    ImplementedBy,
    Extends,
    Implements,
}

impl Kin {
    /// The kin a type of kind `sub` is to its base of kind `base`, from
    /// the base's side (`up` false) or its own.
    fn of(sub: &str, base: &str, up: bool) -> Kin {
        let contract = |kind: &str| matches!(kind, "trait" | "interface");
        match (contract(base) && !contract(sub), up) {
            (true, true) => Kin::Implements,
            (true, false) => Kin::ImplementedBy,
            (false, true) => Kin::Extends,
            (false, false) => Kin::ExtendedBy,
        }
    }

    fn heading(self) -> &'static str {
        match self {
            Kin::ExtendedBy => tr!("Extended By"),
            Kin::ImplementedBy => tr!("Implemented By"),
            Kin::Extends => tr!("Extends"),
            Kin::Implements => tr!("Implements"),
        }
    }
}

/// The links of node `i` of the map `kind` laid out as `layout`, each
/// list by name. A function's are the call graph's own — every caller and
/// callee, drawn on the map or not: a map of the largest call trees said
/// of a function called from forty places that two call it. A file's are
/// the import graph's own likewise ([`import_links`]), a type's the type
/// graph's ([`type_links`]), and a project graph's node's that graph's
/// ([`map_links`]). Any other node's are the map's arrows.
pub(crate) fn node_links(
    app: &App,
    kind: crate::Overlay,
    layout: &crate::graphlayout::Layout,
    i: usize,
) -> NodeLinks {
    let mut links = match kind {
        crate::Overlay::ProjectCalls => call_links(app, layout, i),
        crate::Overlay::ProjectImports => import_links(app, layout, i),
        crate::Overlay::ProjectTypes => type_links(app, layout, i),
        crate::Overlay::ProjectMaps => map_links(app, layout, i),
    }
    .unwrap_or_else(|| arrow_links(app, kind, layout, i));
    let kin = links.kin.iter_mut().map(|(_, list)| list);
    for list in [&mut links.from, &mut links.to, &mut links.cycle]
        .into_iter()
        .chain(kin)
    {
        list.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.place.cmp(&b.place))
        });
        list.dedup();
    }
    links
}

/// The arrows of `layout` into and out of its node `i`.
fn arrow_links(
    app: &App,
    kind: crate::Overlay,
    layout: &crate::graphlayout::Layout,
    i: usize,
) -> NodeLinks {
    let linked = |k: usize| -> Option<Linked> {
        let node = layout.nodes.get(k)?;
        let place = rel_of(app, &node.file);
        // A file by its name, in its folder, as its graph's own links
        // say one ([`import_links`]).
        let file_name = node
            .file
            .file_name()
            .filter(|_| kind == crate::Overlay::ProjectImports)
            .map(|name| name.to_string_lossy().into_owned());
        Some(Linked {
            name: file_name.unwrap_or_else(|| node.label.clone()),
            // A type is at a line of its file.
            place: match kind {
                crate::Overlay::ProjectTypes if !place.is_empty() => {
                    format!("{place}:{}", node.line)
                }
                crate::Overlay::ProjectImports => folder_of(app, &node.file),
                _ => place,
            },
            node: Some(k),
            file: node.file.clone(),
            line: node.line,
            explained: None,
            takes: None,
            why: None,
        })
    };
    NodeLinks {
        from: layout
            .edges
            .iter()
            .filter(|&&(a, b)| b == i && a != i)
            .filter_map(|&(a, _)| linked(a))
            .collect(),
        to: layout
            .edges
            .iter()
            .filter(|&&(a, b)| a == i && b != i)
            .filter_map(|&(_, b)| linked(b))
            .collect(),
        // A file is explained as one; a plugin's node is not.
        explained: layout
            .nodes
            .get(i)
            .filter(|n| kind == crate::Overlay::ProjectImports && !n.file.as_os_str().is_empty())
            .map(|n| crate::explain::Node::File(n.file.clone())),
        ..NodeLinks::default()
    }
}

/// What Explain All wrote of the node `links` are of: its summary, as a
/// short view shows one. None where it wrote none, or failed to.
fn node_about(app: &App, links: &NodeLinks) -> Option<String> {
    let cached = app.proj.explain.cache.get(links.explained.as_ref()?)?;
    (!crate::explain::is_error_summary(&cached.summary))
        .then(|| crate::app::shown_summary(cached).into_owned())
        .filter(|about| !about.is_empty())
}

/// Why the function `from` calls the function `to` — or the file `from`
/// imports the file `to`, or the type `from` uses the type `to` — in the
/// clause Explain All wrote with `from`'s summary — the caller's, the
/// importing file's, the using type's, whichever of the two the panel is
/// of — as plain words. None where it wrote none: the two are
/// not of a kind, `from` has no summary, or its summary is from before
/// reasons were asked for.
fn call_why(
    app: &App,
    from: Option<&crate::explain::Node>,
    to: Option<&crate::explain::Node>,
) -> Option<String> {
    use crate::explain::Node;
    let (from, to) = (from?, to?);
    let cached = app.proj.explain.cache.get(from)?;
    if crate::explain::is_error_summary(&cached.summary) || cached.calls.is_empty() {
        return None;
    }
    let why = match (from, to) {
        (
            Node::Function { .. },
            Node::Function {
                file,
                name,
                ordinal,
            },
        ) => cached.why_calls(file, name, *ordinal)?,
        // What a type uses another for, in the entry of the type that
        // uses it.
        (
            Node::Type { .. },
            Node::Type {
                file,
                name,
                ordinal,
            },
        ) => cached.why_uses(file, name, *ordinal)?,
        (Node::File(from), Node::File(to)) => {
            // The reason is kept under what the import names: the file,
            // or the package or namespace that reaches it.
            let g = &app.proj.import_graph;
            let packages = g.packages();
            g.imports(from).iter().find_map(|edge| {
                let crate::imports::Target::Internal(target) = &edge.target else {
                    return None;
                };
                let reaches = target == to
                    || g.package_files(target, &packages)
                        .is_some_and(|files| files.contains(to));
                reaches.then(|| cached.why_imports(target)).flatten()
            })?
        }
        _ => return None,
    };
    let why = why.replace('`', "");
    let why = why.trim();
    (!why.is_empty()).then(|| why.to_string())
}

/// Where a line may break inside a name too long for one: a zero-width
/// space.
const NAME_BREAK: char = '\u{200B}';

/// `name` with a place to break after each of its seams — `_`, `/`, `.`,
/// `-`, the last `:` of `::` — so one too long for its line goes on at a
/// seam: set as it is, a name has no space to break at and broke
/// mid-word.
fn breakable(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 8);
    let mut chars = name.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        let seam = match c {
            '_' | '/' | '.' | '-' => true,
            ':' => chars.peek() != Some(&':'),
            _ => false,
        };
        if seam && chars.peek().is_some_and(|next| !next.is_whitespace()) {
            out.push(NAME_BREAK);
        }
    }
    out
}

/// The callers and callees of the function node `i` of `layout` is, from
/// the project's call graph; none when the graph has no function there (a
/// graph built again since the map was laid out).
fn call_links(app: &App, layout: &crate::graphlayout::Layout, i: usize) -> Option<NodeLinks> {
    use std::collections::HashMap;
    let g = &app.proj.project_calls.graph;
    let picked = layout.nodes.get(i)?;
    // The function at the node's file and line: where two are (a closure
    // on its function's line), the one the node's label names.
    let here = |id: &usize| {
        let n = g.node(*id);
        n.line == picked.line && n.file == picked.file
    };
    let id = (0..g.node_count())
        .filter(here)
        .max_by_key(|&id| picked.label.contains(g.node(id).name.as_str()))?;
    let on_map: HashMap<(&std::path::Path, usize), usize> = layout
        .nodes
        .iter()
        .enumerate()
        .map(|(k, n)| ((n.file.as_path(), n.line), k))
        .collect();
    // The call graph keys a function as Explain All does.
    let explained = |j: usize| {
        g.key_of(j)
            .map(|(file, name, ordinal)| crate::explain::Node::Function {
                file,
                name,
                ordinal,
            })
    };
    let linked = |&j: &usize| -> Linked {
        let n = g.node(j);
        let node = on_map.get(&(n.file.as_path(), n.line)).copied();
        Linked {
            // As the map names it, where it does.
            name: node.map_or_else(|| n.name.clone(), |k| layout.nodes[k].label.clone()),
            place: format!("{}:{}", rel_of(app, &n.file), n.line),
            node,
            file: n.file.clone(),
            line: n.line,
            explained: explained(j),
            takes: None,
            why: None,
        }
    };
    // A call of itself is no link to another.
    let others = |ids: &[usize]| ids.iter().filter(|&&j| j != id).map(linked).collect();
    let node = g.node(id);
    Some(NodeLinks {
        from: others(g.callers_of(id)),
        to: others(g.callees_of(id)),
        explained: explained(id),
        // A theorem, a section and a cited work are dots of one colour.
        kind: crate::highlight::is_document(&node.file).then(|| {
            let language = crate::highlight::detect(&node.file);
            super::panes::kind_in_words(language, &node.kind).to_string()
        }),
        ..NodeLinks::default()
    })
}

/// The most names a link's row says its import takes: the rest are
/// counted after them.
const TAKEN_MOST: usize = 6;

/// The folder `path` is in, from the project's root: none for a file at
/// the root.
fn folder_of(app: &App, path: &std::path::Path) -> String {
    std::path::Path::new(&rel_of(app, path))
        .parent()
        .map(|folder| folder.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// One thing an import takes from the file it reaches ([`import_taken`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Taken {
    /// A name a `use` brings in; a glob's as its module's (`prelude::*`).
    Name(String),
    /// A module a `mod` declares.
    Mod(String),
    /// A name a `pub use` passes on.
    Reexport(String),
}

/// What the import `edge`, written in a file of the language `lang`,
/// takes from the file `target` it reaches — where its text says: the
/// last name of a Rust `use` path, a glob's with the module it reads
/// (`prelude::*`: a star alone under a row read as a stray mark), a
/// re-export's and a declaration's told apart; the name a Python `from
/// package import name` reads out of the package's own file. None where
/// the import names its file and no more — a `use` of the module itself,
/// and every other language's, whose specifier is the way to the file:
/// the row says that already.
pub(crate) fn import_taken(
    lang: Option<&str>,
    edge: &crate::imports::Edge,
    target: &std::path::Path,
) -> Option<Taken> {
    use clew_core::rustscope;
    fn part(part: Option<&std::ffi::OsStr>) -> &str {
        part.and_then(|s| s.to_str()).unwrap_or("")
    }
    let stem = part(target.file_stem());
    // A module by its file's name, or its folder's where the file is the
    // folder's own (`app/mod.rs`, `shop/__init__.py`).
    let is_module = |name: &str| {
        name == stem
            || (matches!(stem, "mod" | "lib" | "main" | "__init__")
                && name == part(target.parent().and_then(|folder| folder.file_name())))
    };
    match lang? {
        // What a Rattle file takes from AnTT names a module, whole.
        "rattle" if clew_core::rattle::ghost(&edge.specifier).is_some() => None,
        "antt" if edge.kind == crate::imports::EdgeKind::ModDecl => {
            Some(Taken::Mod(edge.specifier.clone()))
        }
        "rust" | "rattle" if edge.kind == crate::imports::EdgeKind::ModDecl => Some(Taken::Mod(
            rustscope::mod_decl_parts(&edge.specifier).0.to_string(),
        )),
        "rust" | "rattle" => {
            let used = rustscope::RustUse::parse(&edge.specifier);
            let last = used.path.rsplit("::").next().unwrap_or("");
            let name = match (used.glob, last.is_empty()) {
                (true, true) => rustscope::GLOB.to_string(),
                (true, false) => format!("{last}::{}", rustscope::GLOB),
                (false, true) => return None,
                (false, false) => last.to_string(),
            };
            if used.reexport {
                Some(Taken::Reexport(name))
            } else {
                (used.glob || !is_module(last)).then_some(Taken::Name(name))
            }
        }
        "python" => {
            let (_, name) = edge.specifier.split_once(clew_core::imports::PY_NAME_SEP)?;
            (!name.is_empty() && !is_module(name)).then(|| Taken::Name(name.to_string()))
        }
        _ => None,
    }
}

/// What an import takes, in a line under its row, as its language
/// writes it: the modules declared (`mod cart`), the names used, then
/// the names passed on — `pub use name`, or several in the braces of
/// one statement (`pub use {a, b}`: "pub use" before each took the
/// line). The first [`TAKEN_MOST`], and how many more after them where
/// that is more than one: "+1" took the room of the name it stood for.
pub(crate) fn taken_said(taken: &[Taken]) -> Option<String> {
    let more = match taken.len().saturating_sub(TAKEN_MOST) {
        0 | 1 => 0,
        more => more,
    };
    let shown = &taken[..taken.len() - more];
    let mut said: Vec<String> = Vec::new();
    said.extend(shown.iter().filter_map(|taken| match taken {
        Taken::Mod(name) => Some(format!("mod {name}")),
        _ => None,
    }));
    said.extend(shown.iter().filter_map(|taken| match taken {
        Taken::Name(name) => Some(name.clone()),
        _ => None,
    }));
    let passed: Vec<&str> = shown
        .iter()
        .filter_map(|taken| match taken {
            Taken::Reexport(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    match passed.as_slice() {
        [] => {}
        [name] => said.push(format!("pub use {name}")),
        names => said.push(format!("pub use {{{}}}", names.join(", "))),
    }
    if more > 0 {
        said.push(format!("+{more}"));
    }
    (!said.is_empty()).then(|| said.join(", "))
}

/// How `from` writes its import of `to`: the line of its first statement
/// of it — of its package's, where it is reached as a file of one (Go,
/// Java); 0 where no statement names either — and what its statements
/// take from it ([`taken_said`]), in the order written, each once.
fn import_written(
    g: &crate::imports::ImportGraph,
    from: &std::path::Path,
    to: &std::path::Path,
) -> (usize, Option<String>) {
    use crate::imports::{Edge, Target};
    let reaches =
        |edge: &Edge, at: &std::path::Path| matches!(&edge.target, Target::Internal(t) if t == at);
    let lang = crate::highlight::detect(from);
    let mut line = None;
    let mut taken: Vec<Taken> = Vec::new();
    for edge in g.imports(from).iter().filter(|edge| reaches(edge, to)) {
        line = Some(line.map_or(edge.line, |first: usize| first.min(edge.line)));
        if let Some(one) = import_taken(lang, edge, to)
            && !taken.contains(&one)
        {
            taken.push(one);
        }
    }
    let line = line.or_else(|| {
        let package = to.parent()?;
        g.imports(from)
            .iter()
            .filter(|edge| reaches(edge, package))
            .map(|edge| edge.line)
            .min()
    });
    (line.unwrap_or(0), taken_said(&taken))
}

/// The files that import the file node `i` of `layout` is, the files it
/// imports, and the files it is in a cycle with, from the project's
/// import graph — every one, drawn on the map or not: a map of a large
/// project's most linked files (`graphlayout::MAX_LAYOUT_NODES`) said of
/// a file ninety import that forty-five do, where its list a click away
/// said ninety. Each by its name and its folder, as that list's rows are:
/// by the map's label and its path it said its name twice. None for a
/// node of no file, and for a file the graph has nothing of (a graph
/// built again since the map was laid out): the map's arrows are what is
/// known of it then.
fn import_links(app: &App, layout: &crate::graphlayout::Layout, i: usize) -> Option<NodeLinks> {
    use std::collections::HashMap;
    let g = &app.proj.import_graph;
    let picked = layout
        .nodes
        .get(i)
        .filter(|node| !node.file.as_os_str().is_empty())?;
    let file = picked.file.as_path();
    let on_map: HashMap<&std::path::Path, usize> = layout
        .nodes
        .iter()
        .enumerate()
        .map(|(k, node)| (node.file.as_path(), k))
        .collect();
    let linked = |other: &std::path::Path, (line, takes): (usize, Option<String>)| Linked {
        name: other
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        place: folder_of(app, other),
        node: on_map.get(other).copied(),
        file: other.to_path_buf(),
        line,
        // A file, as Explain All explains it: its reason for an import
        // is in its entry (`call_why`).
        explained: Some(crate::explain::Node::File(other.to_path_buf())),
        takes,
        why: None,
    };
    let links = NodeLinks {
        // An importer off the map opens at its import of this file; a
        // page that links to it, at its link.
        from: g
            .reached_from(file)
            .iter()
            .filter(|other| other.as_path() != file)
            .map(|other| linked(other, import_written(g, other, file)))
            .collect(),
        to: g
            .imported_files(file, &g.packages())
            .iter()
            .map(|other| linked(other, (0, import_written(g, file, other).1)))
            .collect(),
        cycle: app
            .proj
            .import_cycles
            .iter()
            .find(|cycle| cycle.iter().any(|other| other == file))
            .map(|cycle| {
                cycle
                    .iter()
                    .filter(|other| other.as_path() != file)
                    .map(|other| linked(other, (0, None)))
                    .collect()
            })
            .unwrap_or_default(),
        explained: Some(crate::explain::Node::File(file.to_path_buf())),
        ..NodeLinks::default()
    };
    (!(links.from.is_empty() && links.to.is_empty() && links.cycle.is_empty())).then_some(links)
}

/// The names in `said` as a line under a row says them: the first
/// [`TAKEN_MOST`], and how many more after them where that is more than
/// one, as an import's names are ([`taken_said`]). None of none.
fn names_said(said: Vec<String>) -> Option<String> {
    let more = match said.len().saturating_sub(TAKEN_MOST) {
        0 | 1 => 0,
        more => more,
    };
    let mut shown: Vec<String> = said;
    shown.truncate(shown.len() - more);
    if more > 0 {
        shown.push(format!("+{more}"));
    }
    (!shown.is_empty()).then(|| shown.join(", "))
}

/// What the type node `i` of `layout` is — its kind, and what its doc
/// comment says of it — and every type it is related to, from the
/// project's type graph, drawn on the map or not: a map of a large
/// project's most related types (`graphlayout::MAX_LAYOUT_NODES`) said of
/// a type that uses seventy-nine that it uses twenty-four. Its subtypes
/// and bases apart from what uses it and what it uses ([`Kin`]): the two
/// were one list, an implemented trait among the fields' types. Each by
/// its name and its file's — its path and line said the name's place
/// twice over, and took the row — and, under a type used, what it is
/// used for, where Explain All has said (`call_why`); until then the
/// members that name it (`customer, total()`): its own under what it
/// uses, the other type's under what uses it. One off the map opens where it is
/// declared — one that uses the picked type, at the first member that
/// names it. None for a node the graph has no type at (a graph built
/// again since the map was laid out): the map's arrows are what is known
/// of it then.
fn type_links(app: &App, layout: &crate::graphlayout::Layout, i: usize) -> Option<NodeLinks> {
    use crate::typegraph::{Related, Relation, TypeNode};
    use std::collections::HashMap;
    let g = &app.proj.type_graph;
    let picked = layout.nodes.get(i)?;
    let id = g.at(&picked.file, picked.line, &picked.label)?;
    let here = &g.nodes[id];
    let on_map: HashMap<(&std::path::Path, usize), usize> = layout
        .nodes
        .iter()
        .enumerate()
        .map(|(k, node)| ((node.file.as_path(), node.line), k))
        .collect();
    let explained = |t: &TypeNode| crate::explain::Node::Type {
        file: t.file.clone(),
        name: t.name.clone(),
        ordinal: t.ordinal,
    };
    // `related`, a type at the other end of an edge that starts at `user`.
    let linked = |related: &Related, user: &TypeNode, opens_at_use: bool| -> Linked {
        let other = &g.nodes[related.other];
        let members = || {
            related
                .through
                .iter()
                .filter_map(|&m| user.members.get(m as usize))
        };
        Linked {
            name: other.name.clone(),
            place: other
                .file
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            node: on_map.get(&(other.file.as_path(), other.line)).copied(),
            file: other.file.clone(),
            line: members()
                .next()
                .filter(|_| opens_at_use)
                .map_or(other.line, |member| member.line),
            // A type, as Explain All explains it: its reason for a use is
            // in the entry of the type that uses (`call_why`).
            explained: Some(explained(other)),
            // An inherited type is named by the declaration, which the
            // list's heading says.
            takes: (related.relation == Relation::Uses)
                .then(|| names_said(members().map(|member| member.said()).collect()))
                .flatten(),
            why: None,
        }
    };
    let mut links = NodeLinks {
        kind: Some(here.kind.clone()),
        doc: here.about(),
        explained: Some(explained(here)),
        ..NodeLinks::default()
    };
    let mut kin: std::collections::BTreeMap<Kin, Vec<Linked>> = Default::default();
    for related in g.led_from(id) {
        let other = &g.nodes[related.other];
        let row = linked(&related, other, true);
        match related.relation {
            Relation::Inherits => kin
                .entry(Kin::of(&other.kind, &here.kind, false))
                .or_default()
                .push(row),
            Relation::Uses => links.from.push(row),
        }
    }
    for related in g.leads_to(id) {
        let other = &g.nodes[related.other];
        let row = linked(&related, here, false);
        match related.relation {
            Relation::Inherits => kin
                .entry(Kin::of(&here.kind, &other.kind, true))
                .or_default()
                .push(row),
            Relation::Uses => links.to.push(row),
        }
    }
    links.kin = kin.into_iter().collect();
    Some(links)
}

/// The most lines of a node's detail its panel says.
const MAP_SAID_MOST: usize = 6;

/// What the node `i` of a project graph's map is linked with: the graph's
/// own arrows to and from it — every one, to a node the map draws or not.
/// A map of a part of a large graph (`project_map_layout`) said of a
/// module with thirty arrows that nothing led from it: the nodes at their
/// ends were not drawn. One row for each node at an arrow's other end,
/// with what the arrows between the two say under it (`impl`, `handled
/// by`) — the one thing a line on the map cannot. With them what kind of
/// node it is, what the graph says of it, and what it is to Explain All,
/// where it is something that explains ([`map_explained`]): nothing is
/// asked of a model for it. None for a node the graph no longer has at
/// its place (read again since the map was laid out): the map's arrows
/// are what is known of it then.
fn map_links(app: &App, layout: &crate::graphlayout::Layout, i: usize) -> Option<NodeLinks> {
    use std::collections::{BTreeMap, HashMap};
    let map = app.proj.maps.get(app.selected_map_index()?)?;
    let id = *layout.origin.get(i)?;
    let (here, picked) = (map.nodes.get(id)?, layout.nodes.get(i)?);
    let root = app
        .proj
        .project
        .as_ref()
        .map(|p| p.root.clone())
        .unwrap_or_default();
    let abs = |n: &clew_protocol::MapNode| match n.file.is_empty() {
        true => std::path::PathBuf::new(),
        false => root.join(&n.file),
    };
    // The node at its place, under its name: the map's label for one of
    // two of a name is its name and what tells it from the other.
    if !picked.label.contains(here.label.as_str()) || abs(here) != picked.file {
        return None;
    }
    let drawn: HashMap<usize, usize> = layout
        .origin
        .iter()
        .enumerate()
        .map(|(k, &at)| (at, k))
        .collect();
    let functions = functions_at(app);
    let explained = map_explained(app, &functions, &abs(here), here.line, &here.label);
    // Why an arrow is there — one of `words`, from the node labelled
    // `from` to the one labelled `to`: the reason Explain All wrote for
    // it, kept in the entry of what it starts at (`owner`), as plain
    // words. None where it wrote none.
    let why = |owner: Option<&crate::explain::Node>, from: &str, words: &[&str], to: &str| {
        let cached = app.proj.explain.cache.get(owner?)?;
        if crate::explain::is_error_summary(&cached.summary) || cached.calls.is_empty() {
            return None;
        }
        let why = words
            .iter()
            .find_map(|word| cached.why_linked(&map.id, from, word, to))?
            .replace('`', "");
        let why = why.trim();
        (!why.is_empty()).then(|| why.to_string())
    };
    // What the arrows between it and each other node say, by that node.
    type Said<'a> = BTreeMap<usize, Vec<&'a str>>;
    let (mut from, mut to) = (Said::new(), Said::new());
    for e in &map.edges {
        // An arrow from a node to itself is no link to another.
        if e.from == e.to || e.from >= map.nodes.len() || e.to >= map.nodes.len() {
            continue;
        }
        let words = if e.to == id {
            from.entry(e.from).or_default()
        } else if e.from == id {
            to.entry(e.to).or_default()
        } else {
            continue;
        };
        if !e.label.is_empty() && !words.contains(&e.label.as_str()) {
            words.push(&e.label);
        }
    }
    let linked = |leads_here: bool, (&other, words): (&usize, &Vec<&str>)| {
        let n = &map.nodes[other];
        let said: Vec<String> = words.iter().map(|word| map_text(word)).collect();
        let there = map_explained(app, &functions, &abs(n), n.line, &n.label);
        // The arrow's reason is of the node it starts at: the other
        // one's, where it leads here.
        let why = match leads_here {
            true => why(there.as_ref(), &n.label, words, &here.label),
            false => why(explained.as_ref(), &here.label, words, &n.label),
        };
        Linked {
            name: n.label.clone(),
            place: match n.file.is_empty() {
                true => String::new(),
                false => format!("{}:{}", n.file, n.line.max(1)),
            },
            node: drawn.get(&other).copied(),
            file: abs(n),
            line: n.line.max(1),
            // What it is to Explain All, where it is something that
            // explains: its row says what it has written of it
            // ([`map_row_said`]).
            explained: there,
            takes: (!said.is_empty()).then(|| said.join(", ")),
            why,
        }
    };
    // What its graph says of it — but a line on an arrow of its own
    // (`impl for Depot at …`: what the arrow says, and the node at its
    // other end), which that node's row says.
    let names: Vec<&str> = from
        .keys()
        .chain(to.keys())
        .map(|&other| map.nodes[other].label.as_str())
        .collect();
    let words: Vec<&str> = from
        .values()
        .chain(to.values())
        .flatten()
        .copied()
        .collect();
    let of_a_link = |line: &str| {
        words.iter().any(|word| {
            line.strip_prefix(word)
                .is_some_and(|rest| rest.starts_with(' '))
        }) && line
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|name| names.contains(&name))
    };
    let lines: Vec<&str> = here
        .detail
        .lines()
        .filter(|line| !of_a_link(line))
        .collect();
    let mut said: Vec<String> = lines
        .iter()
        .take(MAP_SAID_MOST)
        .map(|line| map_text(line))
        .collect();
    if lines.len() > MAP_SAID_MOST {
        said.push("…".into());
    }
    Some(NodeLinks {
        from: from.iter().map(|at| linked(true, at)).collect(),
        to: to.iter().map(|at| linked(false, at)).collect(),
        name: Some(here.label.clone()),
        kind: Some(map_kind_label(&here.kind).to_string()).filter(|kind| !kind.is_empty()),
        explained,
        said: (!said.is_empty()).then(|| said.join("\n")),
        ..NodeLinks::default()
    })
}

/// What a project graph's node at `line` of `file` is to Explain All,
/// where it is something that explains: the type declared there, or the
/// function, where the node's `label` names it — a trait of the trait
/// graph, a route's handler — or its file, for a node that is its file (a
/// module, at its top). What it has written of that is said in the node's
/// panel; none is asked for.
fn map_explained(
    app: &App,
    functions: &FunctionsAt<'_>,
    file: &std::path::Path,
    line: usize,
    label: &str,
) -> Option<crate::explain::Node> {
    use crate::explain::Node;
    if file.as_os_str().is_empty() {
        return None;
    }
    let types = &app.proj.type_graph;
    let named = types
        .at(file, line, label)
        .map(|id| &types.nodes[id])
        .filter(|t| label.contains(t.name.as_str()));
    if let Some(t) = named {
        return Some(Node::Type {
            file: t.file.clone(),
            name: t.name.clone(),
            ordinal: t.ordinal,
        });
    }
    let calls = &app.proj.project_calls.graph;
    let function = functions
        .get(&(file, line))
        .into_iter()
        .flatten()
        .copied()
        .find(|&id| label.contains(calls.node(id).name.as_str()));
    if let Some((file, name, ordinal)) = function.and_then(|id| calls.key_of(id)) {
        return Some(Node::Function {
            file,
            name,
            ordinal,
        });
    }
    (line <= 1).then(|| Node::File(file.to_path_buf()))
}

/// The call graph's functions by where each is declared: what a project
/// graph's node is looked for in ([`map_explained`]) — once for a panel of
/// three hundred rows, not once a row through every function.
type FunctionsAt<'a> = std::collections::HashMap<(&'a std::path::Path, usize), Vec<usize>>;

fn functions_at(app: &App) -> FunctionsAt<'_> {
    let calls = &app.proj.project_calls.graph;
    let mut at = FunctionsAt::new();
    for id in 0..calls.node_count() {
        let n = calls.node(id);
        at.entry((n.file.as_path(), n.line)).or_default().push(id);
    }
    at
}

/// The most a row of a project graph's node panel says of what its node
/// is, in characters: a sentence.
const MAP_ROW_ABOUT_MAX: usize = 140;

/// What a row of a project graph's node panel says under its name: why
/// the arrow between its node and the picked one is there, where Explain
/// All wrote that ([`Linked::why`]) — as a Call Graph's row says why the
/// call is made — and else what its node is: the first sentence of what
/// Explain All wrote of it, where it has. Three rows that said `derive`
/// beside `Debug`, `Serialize` and `Deserialize` said nothing under them:
/// none is code of the project's. Under forty rows that each said `impl`,
/// the list named what
/// implements a trait and said of none what it is. What the arrows between
/// it and the picked node say (`impl`) is beside its name ([`linked_row`]):
/// the two were one line, a mark between them, and read as one sentence.
fn map_row_said(app: &App, linked: &Linked) -> Option<String> {
    if linked.why.is_some() {
        return linked.why.clone();
    }
    linked
        .explained
        .as_ref()
        .and_then(|node| app.proj.explain.cache.get(node))
        .filter(|cached| !crate::explain::is_error_summary(&cached.summary))
        .and_then(|cached| {
            crate::architecture::first_sentence(
                &crate::app::shown_summary(cached),
                MAP_ROW_ABOUT_MAX,
            )
        })
}

/// What the two lists of a picked node's panel are headed, on the map
/// `kind`: what leads to it, then what it leads to. A document's passage
/// (`document`) refers to another, and calls none.
fn link_heads(kind: crate::Overlay, document: bool) -> (&'static str, &'static str) {
    match kind {
        crate::Overlay::ProjectCalls if document => (tr!("Used By"), tr!("Uses")),
        crate::Overlay::ProjectCalls => (tr!("Called By"), tr!("Calls")),
        crate::Overlay::ProjectImports => (tr!("Imported By"), tr!("Imports")),
        crate::Overlay::ProjectTypes => (tr!("Used By"), tr!("Uses")),
        crate::Overlay::ProjectMaps => (tr!("Linked From"), tr!("Links To")),
    }
}

/// The picked node in a panel beside the map, set as the Architecture's
/// panel is of the box pointed at — its frame, its head, its sections and
/// rows are that panel's own (`archpage`): the node's dot and name, what
/// language it is in and where it is as labels, then what it is linked
/// with, each a row that picks it in turn, so the graph is walked from
/// here (the camera goes to each: `App::update`'s `GraphMsg::Picked`),
/// and the way into its code. One the map does not draw opens where it
/// is. On a dense map a node's lines are not to be followed by eye, and
/// the row over the map said only what the node's label did. None for a
/// pick the map no longer has.
pub(crate) fn node_panel<'a>(
    app: &'a App,
    overlay: crate::Overlay,
    pick: &'a crate::app::model::GraphPick,
) -> Option<Element<'a, Message>> {
    use super::archpage as panel;
    let layout = app
        .proj
        .graph_layout
        .as_ref()
        .filter(|_| app.proj.graph_layout_for == Some(overlay))?;
    layout
        .nodes
        .get(pick.node)
        .filter(|n| n.label == pick.label && n.file == pick.file)?;
    let links = app.proj.view_memo.node_links.get_or(
        (
            app.proj.graph_layout_rev,
            app.proj.project_calls.graph_rev,
            app.proj.import_graph_rev,
            app.proj.type_graph_key,
            pick.node,
        ),
        || node_links(app, overlay, layout, pick.node),
    );
    // Its dot the node's own on the map; its language, and where it is —
    // a path cut at its start: its file and line are what tell it apart.
    let defined = !pick.file.as_os_str().is_empty();
    let language = clew_core::imports::language_of(&pick.file).filter(|_| defined);
    let is_text = clew_core::highlight::is_document(&pick.file);
    let mut facts: Vec<panel::Fact> = Vec::new();
    // What kind of type it is first, in its code's own word: a struct and
    // the trait it implements were two dots of one colour.
    if let Some(kind) = &links.kind {
        facts.push((kind.clone(), None));
    }
    if let Some(name) = language.and_then(clew_core::highlight::lang_name) {
        facts.push((name.to_string(), None));
    }
    let place = pick_place(app, overlay, pick);
    if !place.is_empty() {
        let room = NODE_PANEL_TEXT_W - 2.0 * 6.0;
        facts.push((
            super::steady::elide_start(&place, ts::CAPTION, crate::fonts::UI, room),
            None,
        ));
    }
    // Its name as the map and the rows under it set one, in the title's
    // weight; one too long for the line breaks at its seams.
    let title_room = NODE_PANEL_TEXT_W
        - NODE_STEPS_W
        - panel::PANEL_ACTION_GAP
        - (panel::PANEL_DOT + panel::PANEL_DOT_GAP);
    let name = links.name.as_deref().unwrap_or(pick.label.as_str());
    let fits = super::steady::width_of(name, ts::SUBTITLE, crate::fonts::UI_SEMIBOLD) <= title_room;
    let title = if fits {
        name.to_string()
    } else {
        breakable(name)
    };
    // Back and Forward along the nodes picked, at the title's right: both
    // there from the first node, the one with nowhere to go faded as any
    // control that can do nothing now is (`toolbar::DISABLED_OPACITY`),
    // and not pressed. Set in a dimmer grey it was a shade off the one
    // that works, and read as working; left out, the other stood alone at
    // the head, a mark with nothing beside it, and came and went under
    // the pointer. Coming with the second node, they took their room
    // from the name beside them.
    let step = |mark: Glyph, name: &'static str, able: bool, action: crate::keymap::Action| {
        let message = match action {
            crate::keymap::Action::GoBack => crate::ReadingMsg::GoBack,
            _ => crate::ReadingMsg::GoForward,
        };
        let icon = if able {
            glyph::icon(mark, theme::fg_muted(), NODE_STEP_ICON)
        } else {
            glyph::icon_faded(
                mark,
                theme::fg_muted(),
                NODE_STEP_ICON,
                super::toolbar::DISABLED_OPACITY,
            )
        };
        chrome_tip(
            button(icon)
                .style(theme::toolbar_button)
                .padding(NODE_STEP_PAD)
                .on_press_maybe(able.then(|| super::heard::said(name, Message::Reading(message)))),
            name,
            Some(app.keymap.chord(action).caps()),
        )
    };
    let steps = row![
        step(
            Glyph::ChevronLeft,
            tr!("Back"),
            app.can_go_back(),
            crate::keymap::Action::GoBack,
        ),
        step(
            Glyph::ChevronRight,
            tr!("Forward"),
            app.can_go_forward(),
            crate::keymap::Action::GoForward,
        ),
    ]
    .spacing(NODE_STEP_GAP);
    // Its dot the node's own on the map, a node defined in no file's too:
    // the map draws one for it.
    let head = panel::panel_head(
        Some(lang_dot_color(language)),
        title,
        false,
        facts,
        None,
        Some(steps.into()),
    );
    let mut col = column![head].spacing(18);
    // What it does, where Explain All has said — until then what a
    // type's own doc comment says it is: nothing in its place where
    // neither has.
    if let Some(about) = node_about(app, &links).or_else(|| links.doc.clone()) {
        col = col.push(panel::panel_about(about));
    }
    // What its graph says of it, a fact a line, quieter than what it does.
    if let Some(said) = &links.said {
        col = col.push(panel::inset(
            text(said.clone())
                .size(ts::SMALL)
                .line_height(1.4)
                .color(theme::fg_muted()),
        ));
    }
    let (from, to) = link_heads(overlay, crate::highlight::is_document(&pick.file));
    // The files it is in an import cycle with first, under the mark its
    // node has on the map: what the ring round it is, said where the
    // reader looks for what the node is. Then a type's subtypes and its
    // bases; then what leads to it, and what it leads to.
    let mut lists: Vec<(&str, &Vec<Linked>, Option<bool>, bool)> =
        vec![(tr!("In a Cycle With"), &links.cycle, None, true)];
    lists.extend(
        links
            .kin
            .iter()
            .map(|(kin, list)| (kin.heading(), list, None, false)),
    );
    lists.extend([
        (from, &links.from, Some(true), false),
        (to, &links.to, Some(false), false),
    ]);
    for (words, list, calls_it, ringed) in lists {
        // A list of none is not headed: "Calls 0" said what its absence does.
        if list.is_empty() {
            continue;
        }
        let mut rows: Vec<Element<'a, Message>> = list
            .iter()
            .take(NODE_LINKS_MOST)
            .map(|linked| {
                // Why the one calls or imports the other: the reason of
                // the caller, or of the importing file, on either list —
                // and, of an import nothing has explained, what it takes.
                let (here, there) = (links.explained.as_ref(), linked.explained.as_ref());
                if overlay == crate::Overlay::ProjectMaps {
                    // Of a project graph's node, what its arrow says
                    // beside its name, and what it is under it.
                    let how = linked.takes.clone();
                    return linked_row(layout, overlay, linked, how, map_row_said(app, linked));
                }
                let why = calls_it
                    .and_then(|calls_it| match calls_it {
                        true => call_why(app, there, here),
                        false => call_why(app, here, there),
                    })
                    .or_else(|| linked.takes.clone());
                linked_row(layout, overlay, linked, None, why)
            })
            .collect();
        if list.len() > NODE_LINKS_MOST {
            rows.push(panel::panel_link(
                text(tr!("… and {n} more", n = list.len() - NODE_LINKS_MOST))
                    .size(ts::SMALL)
                    .color(theme::dim()),
                None,
            ));
        }
        // How many, at the heading's end, over the rows' own right column.
        let heading = row![panel::panel_heading(words)]
            .push(ringed.then(cycle_mark))
            .spacing(CYCLE_MARK_GAP)
            .align_y(iced::Center);
        let heading = row![
            heading,
            space().width(Fill),
            text(super::docs_stats::fmt_thousands(list.len()))
                .size(ts::CAPTION)
                .color(theme::dim()),
        ]
        .align_y(iced::Center);
        col = col.push(column![panel::inset(heading), panel::rows(rows)].spacing(4));
    }
    // The way into its code under what scrolls, where it stays from one
    // node to the next.
    // A node defined in no file keeps it, faded and unpressed: gone, the
    // panel's foot came and went from one node to the next.
    let open = panel::inset(panel::panel_way(
        if is_text {
            tr!("Open File")
        } else {
            tr!("Open Code")
        },
        pick.open.as_deref().cloned(),
    ));
    // Keyed by its node: the next node's panel starts at its top, not
    // where the last one's long list was scrolled to.
    let framed = panel::panel_frame(col, Some(open), true)
        .width(NODE_PANEL_COVER)
        .height(Fill);
    Some(
        iced::widget::keyed::Column::with_children([(pick.node, framed.into())])
            .width(NODE_PANEL_COVER)
            .height(Fill)
            .into(),
    )
}

/// One of a picked node's links, a row of its panel as a box is one of
/// the Architecture's: its dot — its node's on the map — its name, and at
/// the row's end where it is, where the row has room to say it (a path
/// cut at its start). On the map it is picked in turn; off it (paler) it
/// opens where it is. Under its name `why`: what the call between it and
/// the picked function is for, where Explain All has said — quieter than
/// the name, under where the name starts, in as many lines as it takes.
/// `how` is what a project graph's arrow says of the link (`impl`): a word
/// beside the name, as a list's row says a node's kind — on a line of its
/// own under the name where the name leaves it no room.
fn linked_row<'a>(
    layout: &crate::graphlayout::Layout,
    kind: crate::Overlay,
    linked: &Linked,
    how: Option<String>,
    why: Option<String>,
) -> Element<'a, Message> {
    let on_press = match linked.node {
        // The camera goes with it: it may be anywhere on the map.
        Some(k) => node_pick(layout, kind, k).map(|pick| Message::Graph(GraphMsg::GoTo(pick))),
        None => (!linked.file.as_os_str().is_empty()).then(|| match linked.line {
            0 => Message::Graph(GraphMsg::OverlayOpenImports(linked.file.clone())),
            line => Message::Graph(GraphMsg::OverlayOpenAt {
                abs: linked.file.clone(),
                line,
            }),
        }),
    };
    let drawn = linked.node.is_some();
    let dot = lang_dot_color(clew_core::imports::language_of(&linked.file));
    // The name whole while it can be: the place has what it leaves.
    let room = NODE_PANEL_TEXT_W - LINKED_DOT - LINKED_GAP;
    let name = super::steady::elide_end(&linked.name, ts::BASE, crate::fonts::UI, room);
    let after_name = room - super::steady::width_of(&name, ts::BASE, crate::fonts::UI);
    // What the arrow says, whole beside the name or whole under it: cut,
    // `handled b…` said less than nothing.
    let how_w = how
        .as_deref()
        .map(|how| super::steady::width_of(how, ts::SMALL, crate::fonts::UI));
    let beside = how_w.is_some_and(|w| w + LINKED_GAP <= after_name);
    let said = |how: String| {
        text(how)
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None)
    };
    let (how_beside, how_under) = match how {
        Some(how) if beside => (Some(said(how)), None),
        how => (None, how),
    };
    // What the place has: the row less the name and what stands beside
    // it, and the gap either side of what pushes the place to the row's
    // end.
    let left =
        after_name - how_w.filter(|_| beside).map_or(0.0, |w| w + LINKED_GAP) - 2.0 * LINKED_GAP;
    // Whole, or from a folder on: cut inside its file's name
    // ("…sts.rs:67") a place says nowhere.
    let place = Some(&linked.place)
        .filter(|place| left >= LINKED_PLACE_MIN_W && !place.is_empty())
        .map(|place| super::steady::elide_start(place, ts::SMALL, crate::fonts::UI, left))
        .filter(|cut| *cut == linked.place || cut.starts_with("…/"))
        .map(|cut| {
            text(cut)
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::None)
        });
    let line = row![
        super::archpage::role_dot(
            if drawn {
                dot
            } else {
                theme::with_alpha(dot, 0.35)
            },
            LINKED_DOT
        ),
        text(name)
            .size(ts::BASE)
            .color(if drawn {
                theme::fg()
            } else {
                theme::fg_muted()
            })
            .wrapping(Wrapping::None),
    ]
    .push(how_beside)
    .push(space().width(Fill))
    .push(place)
    .spacing(LINKED_GAP)
    .align_y(iced::Center);
    let under = |words: iced::widget::Text<'a>| {
        container(words).padding(iced::Padding {
            left: LINKED_DOT + LINKED_GAP,
            ..iced::Padding::ZERO
        })
    };
    let how_under = how_under.map(|how| under(said(how)));
    let why = why.map(|why| {
        under(
            text(why)
                .size(ts::SMALL)
                .line_height(1.4)
                .color(theme::fg_muted()),
        )
    });
    super::archpage::panel_link(
        column![line]
            .push(how_under)
            .push(why)
            .spacing(LINKED_WHY_GAP),
        on_press.map(|m| (linked.name.clone(), m)),
    )
}

/// How wide the mark of an import cycle is beside words, and the room
/// between it and them.
const CYCLE_MARK: f32 = 8.0;
const CYCLE_MARK_GAP: f32 = 6.0;

/// The mark of an import cycle beside words: the ring the map draws round
/// each file of one ([`CYCLE_RING`]), in the map's colour for it — the
/// one thing of a cycle's row or heading that is not said in grey.
pub(crate) fn cycle_mark<'a>() -> Element<'a, Message> {
    container(space().width(CYCLE_MARK).height(CYCLE_MARK))
        .style(|_| iced::widget::container::Style {
            border: iced::Border {
                color: theme::with_alpha(theme::warning(), 0.75),
                width: 1.5,
                radius: (CYCLE_MARK / 2.0).into(),
            },
            ..Default::default()
        })
        .into()
}

/// The turn of every map kept in `tree`, each set to `set` first where
/// one is given: how a test marks a map and finds it again after the view
/// around it has changed — a map that began again has its first turn.
#[cfg(test)]
pub(crate) fn map_turns(tree: &mut iced::advanced::widget::Tree, set: Option<f32>) -> Vec<f32> {
    use iced::advanced::widget::tree;
    fn walk(tree: &mut tree::Tree, set: Option<f32>, out: &mut Vec<f32>) {
        if let tree::State::Some(state) = &mut tree.state
            && let Some(st) = state.downcast_mut::<GraphState>()
        {
            if let Some(yaw) = set {
                st.yaw = yaw;
            }
            out.push(st.yaw);
        }
        for child in &mut tree.children {
            walk(child, set, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, set, &mut out);
    out
}

/// How far each map in `tree` was moved by hand in 3D (Alt+drag).
#[cfg(test)]
pub(crate) fn map_moves(tree: &iced::advanced::widget::Tree) -> Vec<iced::Vector> {
    use iced::advanced::widget::tree;
    fn walk(tree: &tree::Tree, out: &mut Vec<iced::Vector>) {
        if let tree::State::Some(state) = &tree.state
            && let Some(st) = state.downcast_ref::<GraphState>()
        {
            out.push(st.pan_3d);
        }
        for child in &tree.children {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, &mut out);
    out
}

/// What the Call Graph's map draws, in the words of the two chips beside
/// its title ([`count_chips`]): its functions — of how many, where the
/// project has more than a map holds — and the calls between them.
pub(crate) struct CallsDrawn {
    pub functions: String,
    pub calls: String,
    /// The map holds a part of the project's functions: its largest call
    /// trees (`App::calls_graph_layout`).
    pub partial: bool,
}

/// Whether a call graph of so many `functions` and `passages` of documents
/// is spoken of as a text is, whose passages use and refer to each other,
/// rather than as a program: as most of its nodes are. A book with a script
/// beside it had "call edges", and its chapters were the "Most Called".
fn is_of_text(functions: usize, passages: usize) -> bool {
    passages > functions
}

/// How many nodes of a call graph are `functions`, and how many `passages`
/// of a document: each where there are any, the more of them first.
fn callables_said(functions: usize, passages: usize) -> String {
    let functions_said = || {
        if functions < 1000 {
            trn!("1 function", "{n} functions", functions)
        } else {
            tr!(
                "{n} functions",
                n = super::docs_stats::fmt_thousands(functions)
            )
            .to_string()
        }
    };
    let passages_said = || {
        if passages < 1000 {
            trn!("1 passage", "{n} passages", passages)
        } else {
            tr!(
                "{n} passages",
                n = super::docs_stats::fmt_thousands(passages)
            )
            .to_string()
        }
    };
    let both = |first: String, then: String| tr!("{first}, {then}", first = first, then = then);
    match (functions, passages) {
        (_, 0) => functions_said(),
        (0, _) => passages_said(),
        _ if is_of_text(functions, passages) => both(passages_said(), functions_said()),
        _ => both(functions_said(), passages_said()),
    }
}

/// How many edges a call graph has: calls, or, where it is of a text, the
/// references in it.
fn call_edges_said(edges: usize, of_text: bool) -> String {
    let n = || super::docs_stats::fmt_thousands(edges);
    match (edges < 1000, of_text) {
        (true, true) => trn!("1 reference", "{n} references", edges),
        (true, false) => trn!("1 call edge", "{n} call edges", edges),
        (false, true) => tr!("{n} references", n = n()).to_string(),
        (false, false) => tr!("{n} call edges", n = n()).to_string(),
    }
}

/// What the Call Graph's map draws, for its title to say. None while the
/// map draws nothing: its hint says why.
pub(crate) fn calls_drawn(app: &App) -> Option<CallsDrawn> {
    let calls = crate::Overlay::ProjectCalls;
    if app.proj.overlay != Some(calls) || app.proj.graph_layout_for != Some(calls) {
        return None;
    }
    let layout = app.proj.graph_layout.as_ref()?;
    if layout.nodes.is_empty() {
        return None;
    }
    let partial = layout.total > layout.nodes.len();
    let g = &app.proj.project_calls.graph;
    let passages = match g.passage_count() {
        0 => 0,
        _ => layout
            .nodes
            .iter()
            .filter(|n| crate::highlight::is_document(&n.file))
            .count(),
    };
    let functions = layout.nodes.len() - passages;
    let of_text = is_of_text(functions, passages);
    let total = super::docs_stats::fmt_thousands(layout.total);
    Some(CallsDrawn {
        functions: match (partial, of_text) {
            (true, true) => tr!(
                "{shown} of {total} passages",
                shown = layout.nodes.len(),
                total = total
            )
            .to_string(),
            (true, false) => tr!(
                "{shown} of {total} functions",
                shown = layout.nodes.len(),
                total = total
            )
            .to_string(),
            (false, _) => callables_said(functions, passages),
        },
        calls: call_edges_said(layout.edges.len(), of_text),
        partial,
    })
}

/// Whether the list of the graph `overlay` has the map's search, its rows
/// what it finds: every graph's — the Call Graph's (`project_calls_body`),
/// the Import Graph's (`project_imports_body`), the Type Graph's
/// (`project_types_body`) and a project graph's (`project_maps_body`),
/// whose lists name a part of a project's hundreds. A graph added says
/// here whether its list is one of them.
pub(crate) fn list_is_searched(overlay: crate::Overlay) -> bool {
    match overlay {
        crate::Overlay::ProjectCalls
        | crate::Overlay::ProjectImports
        | crate::Overlay::ProjectTypes
        | crate::Overlay::ProjectMaps => true,
    }
}

/// `n` files, imports and cycles in words, a large count's thousands set
/// apart ("1,789 imports").
pub(crate) fn files_said(n: usize) -> String {
    if n < 1000 {
        trn!("1 file", "{n} files", n)
    } else {
        tr!("{n} files", n = super::docs_stats::fmt_thousands(n)).to_string()
    }
}

fn imports_said(n: usize) -> String {
    if n < 1000 {
        trn!("1 import", "{n} imports", n)
    } else {
        tr!("{n} imports", n = super::docs_stats::fmt_thousands(n)).to_string()
    }
}

/// `n` types, relations and inheritance links in words, as [`files_said`]
/// says a count: "2077 types" stood beside a list whose every other count
/// set its thousands apart.
fn types_said(n: usize) -> String {
    if n < 1000 {
        trn!("1 type", "{n} types", n)
    } else {
        tr!("{n} types", n = super::docs_stats::fmt_thousands(n)).to_string()
    }
}

fn relations_said(n: usize) -> String {
    if n < 1000 {
        trn!("1 relation", "{n} relations", n)
    } else {
        tr!("{n} relations", n = super::docs_stats::fmt_thousands(n)).to_string()
    }
}

fn inherited_said(n: usize) -> String {
    if n < 1000 {
        trn!("{n} inheritance link", "{n} inheritance links", n)
    } else {
        tr!(
            "{n} inheritance links",
            n = super::docs_stats::fmt_thousands(n)
        )
        .to_string()
    }
}

/// What the Type Graph's map draws, in the chips beside its title, as the
/// Import Graph's are ([`imports_drawn`]): its types — of how many, where
/// the project has more than a map holds, which are told under the pointer
/// — the relations between them, and how many of those are inheritance.
/// None while the map draws nothing: its hint says why. The map had no
/// count: nothing said that it drew 160 of a project's 2,077 types.
pub(crate) fn types_drawn(app: &App) -> Option<Vec<Count>> {
    let types = crate::Overlay::ProjectTypes;
    if app.proj.overlay != Some(types) || app.proj.graph_layout_for != Some(types) {
        return None;
    }
    let layout = app.proj.graph_layout.as_ref()?;
    if layout.nodes.is_empty() {
        return None;
    }
    let g = &app.proj.type_graph;
    let total = g.node_count().max(layout.total);
    let partial = total > layout.nodes.len();
    // An edge of the graph between two types the map has nodes for.
    let inherited = app
        .proj
        .view_memo
        .types_inherited
        .get_or(app.proj.graph_layout_rev, || {
            let drawn: std::collections::HashSet<(&std::path::Path, usize)> = layout
                .nodes
                .iter()
                .map(|node| (node.file.as_path(), node.line))
                .collect();
            let on_map = |id: usize| {
                let t = &g.nodes[id];
                drawn.contains(&(t.file.as_path(), t.line))
            };
            g.edges
                .iter()
                .filter(|&&(a, b, relation)| {
                    relation == crate::typegraph::Relation::Inherits && on_map(a) && on_map(b)
                })
                .count()
        });
    Some(vec![
        Count {
            words: if partial {
                tr!(
                    "{shown} of {total} types",
                    shown = layout.nodes.len(),
                    total = super::docs_stats::fmt_thousands(total)
                )
                .to_string()
            } else {
                types_said(layout.nodes.len())
            },
            tip: partial.then(|| tr!("The types with the most relations to and from them")),
        },
        Count::of(relations_said(layout.edges.len())),
        Count::of(inherited_said(*inherited)),
    ])
}

/// `n` nodes and arrows of a project graph in words, as [`files_said`]
/// says a count.
fn nodes_said(n: usize) -> String {
    if n < 1000 {
        trn!("1 node", "{n} nodes", n)
    } else {
        tr!("{n} nodes", n = super::docs_stats::fmt_thousands(n)).to_string()
    }
}

fn arrows_said(n: usize) -> String {
    if n < 1000 {
        trn!("1 arrow", "{n} arrows", n)
    } else {
        tr!("{n} arrows", n = super::docs_stats::fmt_thousands(n)).to_string()
    }
}

/// What a project graph's map draws, in the chips beside its title, as the
/// other graphs' are ([`imports_drawn`]): its nodes — of how many, where
/// the graph has more than a map holds, which are told under the pointer —
/// and the arrows between them. A schema's cards are every table: what
/// its list holds. None while the map draws nothing: its hint says why.
/// The map had no count: nothing said that it drew 160 of a graph's 626
/// nodes.
pub(crate) fn maps_drawn(app: &App) -> Option<Vec<Count>> {
    let maps = crate::Overlay::ProjectMaps;
    if app.proj.overlay != Some(maps) {
        return None;
    }
    let map = app.proj.maps.get(app.selected_map_index()?)?;
    let whole = || listed(app, maps).map(|said| said.into_iter().map(Count::of).collect());
    if map.nodes.is_empty() {
        return None;
    }
    if super::schema::is_tables(map) {
        return whole();
    }
    let layout = app
        .proj
        .graph_layout
        .as_ref()
        .filter(|_| app.proj.graph_layout_for == Some(maps))?;
    if layout.nodes.is_empty() {
        return None;
    }
    // The map of the graph picked before, until this one's is laid out:
    // the graph's own counts are said over it.
    if layout.total != map.nodes.len() || layout.origin.len() != layout.nodes.len() {
        return whole();
    }
    let partial = layout.total > layout.nodes.len();
    Some(vec![
        Count {
            words: if partial {
                tr!(
                    "{shown} of {total} nodes",
                    shown = layout.nodes.len(),
                    total = super::docs_stats::fmt_thousands(layout.total)
                )
                .to_string()
            } else {
                nodes_said(layout.nodes.len())
            },
            tip: partial
                .then(|| tr!("The nodes with the most arrows, and what they are linked with")),
        },
        Count::of(arrows_said(layout.edges.len())),
    ])
}

/// What the Import Graph's map draws, in the chips beside its title: its
/// files — of how many, where the project has more than a map holds
/// (`graphlayout::MAX_LAYOUT_NODES`), which are told under the pointer —
/// the imports between them, and the project's cycles, whose files it
/// rings. None while the map draws nothing: its hint says why. The map
/// had no count: nothing said that it drew 160 of a project's 532 files.
pub(crate) fn imports_drawn(app: &App) -> Option<Vec<Count>> {
    let imports = crate::Overlay::ProjectImports;
    if app.proj.overlay != Some(imports) || app.proj.graph_layout_for != Some(imports) {
        return None;
    }
    let layout = app.proj.graph_layout.as_ref()?;
    if layout.nodes.is_empty() {
        return None;
    }
    // Of every file the list counts: a file of a language the map does not
    // draw is one it leaves out too.
    let total = app.import_ranks_shown().files.max(layout.total);
    let partial = total > layout.nodes.len();
    Some(vec![
        Count {
            words: if partial {
                tr!(
                    "{shown} of {total} files",
                    shown = layout.nodes.len(),
                    total = super::docs_stats::fmt_thousands(total)
                )
                .to_string()
            } else {
                files_said(layout.nodes.len())
            },
            tip: partial.then(|| tr!("The files with the most imports to and from them")),
        },
        Count::of(imports_said(layout.edges.len())),
        Count::of(trn!(
            "1 cycle",
            "{n} cycles",
            app.import_cycles_shown().len()
        )),
    ])
}

/// The room between a graph's title and the chips beside it, over the
/// header's own gap.
const CHIPS_LEAD: f32 = 8.0;
/// A chip's padding either side of its words, and the room between two.
const CHIP_PAD_X: f32 = 6.0;
const CHIP_GAP: f32 = 4.0;

/// A count beside a graph's title: its words, and what the pointer over
/// them is told, where they leave something unsaid.
pub(crate) struct Count {
    pub(crate) words: String,
    pub(crate) tip: Option<&'static str>,
}

impl Count {
    pub(crate) fn of(words: String) -> Self {
        Self { words, tip: None }
    }
}

impl CallsDrawn {
    /// Its two chips. Which functions a part of them is: said under the
    /// pointer, where a clause after the count made a sentence of it.
    fn counts(self) -> Vec<Count> {
        vec![
            Count {
                words: self.functions,
                tip: self
                    .partial
                    .then(|| tr!("The largest call trees, from the entry points down")),
            },
            Count::of(self.calls),
        ]
    }
}

/// What a graph's list holds, in the words of the chips beside its title
/// ([`count_chips`]): none while it lists nothing — its hint says why.
pub(crate) fn listed(app: &App, overlay: crate::Overlay) -> Option<Vec<String>> {
    match overlay {
        crate::Overlay::ProjectCalls => {
            let g = &app.proj.project_calls.graph;
            (!g.is_empty()).then(|| {
                // Of the languages it is narrowed to, as its rankings are.
                let (functions, passages, edges) = if app.graph_only(overlay).is_all() {
                    (g.function_count(), g.passage_count(), g.edge_count())
                } else {
                    let summary = calls_summarized(app);
                    (summary.functions, summary.passages, summary.edges)
                };
                vec![
                    callables_said(functions, passages),
                    call_edges_said(edges, is_of_text(functions, passages)),
                ]
            })
        }
        crate::Overlay::ProjectImports => {
            let ranks = app.import_ranks_shown();
            (!app.proj.import_graph.is_empty()).then(|| {
                vec![
                    files_said(ranks.files),
                    imports_said(ranks.internal_edges),
                    trn!(
                        "1 external package",
                        "{n} external packages",
                        ranks.externals.len()
                    ),
                    trn!("1 cycle", "{n} cycles", app.import_cycles_shown().len()),
                ]
            })
        }
        crate::Overlay::ProjectTypes => {
            let g = &app.proj.type_graph;
            (!g.is_empty()).then(|| {
                let only = app.graph_only(overlay);
                let (types, relations, inherited) = if only.is_all() {
                    (g.node_count(), g.edge_count(), g.inherits_count())
                } else {
                    // The languages' types, and what relates two of them.
                    *app.proj.view_memo.types_counted.get_or(
                        (app.proj.type_graph_key, only.clone()),
                        || {
                            let of = |id: usize| only.takes(&g.nodes[id].file);
                            let among = || g.edges.iter().filter(|e| of(e.0) && of(e.1));
                            (
                                (0..g.nodes.len()).filter(|&id| of(id)).count(),
                                among().count(),
                                among()
                                    .filter(|e| e.2 == crate::typegraph::Relation::Inherits)
                                    .count(),
                            )
                        },
                    )
                };
                vec![
                    types_said(types),
                    relations_said(relations),
                    inherited_said(inherited),
                ]
            })
        }
        // Which graph it is, its picker says beside them.
        crate::Overlay::ProjectMaps => {
            let map = app.proj.maps.get(app.selected_map_index()?)?;
            Some(vec![
                nodes_said(map.nodes.len()),
                arrows_said(map.edges.len()),
            ])
        }
    }
}

/// What a map draws or a list holds, beside its title: each count a chip,
/// as a weak spot's reasons are — and how wide they stand, for the header
/// to know what fits beside them. A grey sentence stood alone under the
/// map's title, in the picked node's place: there it read as a stray
/// line, and went as soon as a node was picked. And an accent sentence
/// headed each list: the same counts said another way a click away, in
/// the colour of something to press.
pub(crate) fn count_chips<'a>(counts: Vec<Count>) -> (Element<'a, Message>, f32) {
    let width = |words: &str| {
        super::steady::width_of(words, ts::CAPTION, crate::fonts::UI) + 2.0 * CHIP_PAD_X
    };
    let w = counts.iter().map(|count| width(&count.words)).sum::<f32>()
        + CHIP_GAP * counts.len().saturating_sub(1) as f32;
    let chips = counts.into_iter().map(|count| {
        let chip = container(
            text(count.words)
                .size(ts::CAPTION)
                .color(theme::fg_muted())
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .padding(theme::chip_pad(CHIP_PAD_X))
        .style(theme::chip);
        match count.tip {
            Some(tip) => chrome_tip(chip, tip, None),
            None => chip.into(),
        }
    });
    (
        iced::widget::Row::with_children(chips)
            .spacing(CHIP_GAP)
            .align_y(iced::Center)
            .into(),
        w,
    )
}

/// `counts` as chips beside a page's title of the heading's size, in the
/// title's own row: after it by what a graph's are after its own, and on
/// its baseline (see `graph_header`).
pub(crate) fn counts_beside_title<'a>(counts: Vec<Count>) -> Element<'a, Message> {
    // Less what a chip already sets its words under its own middle.
    let pad = theme::chip_pad(0.0);
    let drop =
        super::steady::baseline_drop(ts::HEADING, ts::CAPTION) - (pad.top - pad.bottom) / 2.0;
    container(count_chips(counts).0)
        .padding(Padding {
            left: HEADER_GAP + CHIPS_LEAD,
            top: 2.0 * drop,
            ..Padding::ZERO
        })
        .into()
}

/// How wide the control beside a graph dialog's title is, as
/// `project_graph_modal` draws it — measured in the words of the language
/// spoken, for the header to know whether the map's controls fit beside it.
pub(crate) fn graph_extra_w(_app: &App, overlay: crate::Overlay) -> f32 {
    match overlay {
        crate::Overlay::ProjectCalls | crate::Overlay::ProjectImports => 0.0,
        crate::Overlay::ProjectTypes => super::meter::WORKING,
        // Its picker is beside its title ([`map_picker_w`]).
        crate::Overlay::ProjectMaps => 0.0,
    }
}

/// The room either side of the words in the picker of the project's
/// graphs: a field's.
const MAP_PICKER_PAD_X: f32 = 10.0;

/// How wide the picker of the project's graphs stands ([`map_picker`]):
/// as its widest graph's name, whichever is picked.
pub(crate) fn map_picker_w(app: &App) -> f32 {
    let names: Vec<String> = app
        .proj
        .maps
        .iter()
        .map(|m| MapChoice::of(m).to_string())
        .collect();
    super::picker::well_width(names.iter().map(String::as_str), ts::BASE, MAP_PICKER_PAD_X)
}

/// Node `i` of the map `kind` laid out as `layout`, picked: what it is,
/// and how to open it, where it opens anything.
pub(crate) fn node_pick(
    layout: &crate::graphlayout::Layout,
    kind: crate::Overlay,
    i: usize,
) -> Option<crate::app::model::GraphPick> {
    let node = layout.nodes.get(i)?;
    Some(crate::app::model::GraphPick {
        node: i,
        label: node.label.clone(),
        file: node.file.clone(),
        open: node_open_message(layout, kind, i).map(Box::new),
    })
}

/// The message that opens node `i` of the map `kind`, if it is part of
/// `layout`.
pub(crate) fn node_open_message(
    layout: &crate::graphlayout::Layout,
    kind: crate::Overlay,
    i: usize,
) -> Option<Message> {
    let node = layout.nodes.get(i)?;
    let file = node.file.clone();
    Some(match kind {
        crate::Overlay::ProjectImports => Message::Graph(GraphMsg::OverlayOpenImports(file)),
        // A function or a type opens where it is defined.
        crate::Overlay::ProjectCalls | crate::Overlay::ProjectTypes => {
            Message::Graph(GraphMsg::OverlayOpenAt {
                abs: file,
                line: node.line,
            })
        }
        // A node defined nowhere (a route's path) opens nothing.
        crate::Overlay::ProjectMaps if file.as_os_str().is_empty() => return None,
        crate::Overlay::ProjectMaps => Message::Graph(GraphMsg::OverlayOpenAt {
            abs: file,
            line: node.line,
        }),
    })
}

/// The nodes of `layout` the map's search `query` finds, best first: a
/// name that is the query, then one that starts with it (or a part of its
/// path does), then one that holds it — case aside — and among each, the
/// weightier first. None for an empty query.
pub(crate) fn graph_matches(layout: &crate::graphlayout::Layout, query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u8, usize)> = layout
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(i, node)| {
            let label = node.label.to_lowercase();
            let parts = || label.split(['/', '\\', ':', '.']);
            let rank = if label == query || parts().any(|p| p == query) {
                0
            } else if label.starts_with(&query) || parts().any(|p| p.starts_with(&query)) {
                1
            } else if label.contains(&query) {
                2
            } else {
                return None;
            };
            Some((rank, i))
        })
        .collect();
    found.sort_by(|(ra, a), (rb, b)| {
        ra.cmp(rb)
            .then(layout.nodes[*b].weight.total_cmp(&layout.nodes[*a].weight))
            .then(layout.nodes[*a].label.cmp(&layout.nodes[*b].label))
    });
    found.into_iter().map(|(_, i)| i).collect()
}

/// The map's search as the canvas draws it: which nodes it found, the one
/// the camera is on and its neighbours — lit, the rest dimmed.
#[derive(Debug, Clone, Default)]
pub(crate) struct Lit {
    pub(crate) found: Vec<bool>,
    pub(crate) near: Vec<bool>,
    pub(crate) focus: Option<usize>,
    /// What it is, for the scene cache: the query and the node in focus.
    pub(crate) key: u64,
}

impl Lit {
    /// Whether node `i` is drawn lit.
    pub(crate) fn lit(&self, i: usize) -> bool {
        self.focus == Some(i)
            || self.found.get(i).copied().unwrap_or(false)
            || self.near.get(i).copied().unwrap_or(false)
    }
}

/// A graph's search, in its header, and how wide it stands with room: one
/// field. On the map, once something is typed, it says at its end which of
/// how many the camera is on, and holds the way to the one before and
/// after. The two steps stood outside it, after it: two marks adrift in the
/// header, dim until something was typed. Over a list, the field alone:
/// its rows are what it found.
pub(crate) fn graph_search_field(app: &App) -> (Element<'_, Message>, f32) {
    let on_map = app.graph_mode;
    let found = app.graph_matches().len();
    let stepping = on_map && !app.graph_search.trim().is_empty();
    // As the Find bar's over the code (`chrome::step`): the grey of the
    // header's icons with another match to go to, dimmed with none. They
    // were that one grey with three matches and with one.
    let step = |g: Glyph, tip: &'static str, forward: bool| -> Element<'_, Message> {
        super::chrome::step(
            g,
            tip,
            None,
            SEARCH_STEP_H,
            (found > 1).then(|| Message::Graph(GraphMsg::SearchStep(forward))),
        )
    };
    // "0/0" where nothing is found: as short in every language, in a
    // field "No Matches" left a few letters of. Said as every place says
    // which of how many (`chrome::nth_of`), the Find bar's count among
    // them: it was "1 of 3" here.
    let steps = stepping.then(|| {
        let at = if found == 0 {
            0
        } else {
            app.graph_found % found + 1
        };
        row![
            super::chrome::level_text(super::chrome::nth_of(at, found), ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::None),
            // The two against each other, one pair: each in a wide square
            // of its own, they stood further apart than from their count.
            row![
                step(Glyph::ChevronLeft, tr!("Previous Match"), false),
                step(Glyph::ChevronRight, tr!("Next Match"), true),
            ]
            .align_y(iced::Center),
        ]
        .spacing(SEARCH_COUNT_GAP)
        .align_y(iced::Center)
    });
    // A find field as every one is (the sidebar's, `sidebar::search_box`):
    // its Search mark, what is typed at the inputs' size, in the chrome's
    // well as tall as theirs, its edge lit while it has the keyboard. It
    // was a plain input of 23, in a smaller size, with no mark.
    let field = container(
        row![
            glyph::icon(Glyph::Search, theme::dim(), 13.0),
            ts::field_in(
                text_input(tr!("Find in the Graph"), &app.graph_search)
                    .id(super::graph_search_id())
                    .on_input(|q| Message::Graph(GraphMsg::Search(q)))
                    .on_submit(Message::Graph(GraphMsg::SearchStep(true)))
                    .style(theme::bare_input),
                GRAPH_FIELD_H - 2.0,
                ts::INTER,
                ts::BASE,
            ),
        ]
        .push(steps)
        .spacing(8)
        .height(Fill)
        .align_y(iced::Center),
    )
    // As wide as the header gives it (`graph_modal_frame`).
    .width(Fill)
    .height(Length::Fixed(GRAPH_FIELD_H))
    // The design's 10 inside its 1 px border, as the sidebar's fields;
    // its steps nearer its end, as far from it as from its top.
    .padding(Padding {
        top: 1.0,
        bottom: 1.0,
        left: 11.0,
        right: if stepping {
            1.0 + SEARCH_STEP_INSET
        } else {
            11.0
        },
    })
    .style(theme::field(!app.graph_search.is_empty()));
    // Escape in it does what it did (`Noop`): the ring is all it adds.
    let field = super::escape_clears::EscapeClears::new(field, Message::Noop).ringed(9.0);
    let width = if on_map {
        GRAPH_SEARCH_W
    } else {
        GRAPH_FIELD_W
    };
    (field.into(), width)
}

/// A plugin's graph that could not be built: why, Try again (the same
/// build), and See its log (Settings → Plugins, its log and what fixes it).
/// `last_shown` when the last build that worked is still drawn.
fn plugin_graph_failure(app: &App, why: &str, last_shown: bool) -> Element<'static, Message> {
    use crate::app::plugins::PluginMsg;
    let plugin = app.shown_graph_plugin_id();
    // Its approved copy is gone or changed: building again fails the same
    // way every time; installing it again (its row says so) is the fix.
    let retry = !plugin
        .as_ref()
        .is_some_and(|id| app.plugins.damaged.contains(id));
    let said = match last_shown {
        false => tr!("This graph could not be built: {reason}", reason = why),
        true => tr!(
            "This graph could not be built again, so it shows the last build: {reason}",
            reason = why
        ),
    };
    row![
        text(said)
            .size(ts::CAPTION)
            .color(theme::warning())
            .width(Fill),
        retry.then(|| {
            button(text(tr!("Try Again")).size(ts::SMALL))
                .style(theme::secondary_button)
                .padding([3, 10])
                .on_press(super::heard::said(
                    tr!("Try Again"),
                    Message::Plugin(PluginMsg::RebuildGraph),
                ))
        }),
        // Try again alone left a graph that fails each time with nowhere
        // to go.
        button(text(tr!("See Its Log")).size(ts::SMALL))
            .style(theme::secondary_button)
            .padding([3, 10])
            .on_press(super::heard::said(
                tr!("See Its Log"),
                // At its row, where its log is.
                match plugin {
                    Some(id) => Message::Plugin(crate::app::plugins::PluginMsg::ShowInSettings(
                        crate::app::plugins::SettingsSpot::Plugin(id),
                    )),
                    None => Message::Settings(SettingsMsg::OpenAt(
                        crate::app::state::SettingsPage::Plugins,
                    )),
                },
            )),
    ]
    .spacing(8)
    .align_y(iced::Center)
    .into()
}

/// The graph picked last in Project Graphs, when its plugin no longer
/// offers it: why, the way back while there is one (its plugin turned off),
/// and a × that keeps the graph shown in its place. It went with no word,
/// the first graph drawn as if picked.
pub(crate) fn hidden_graph_note(app: &App) -> Option<Element<'static, Message>> {
    use crate::app::plugins::{HiddenGraph, PluginMsg};
    let hidden = app.hidden_plugin_graph()?;
    let (said, item, turn_on) = match hidden {
        HiddenGraph::TurnedOff {
            plugin_id,
            plugin,
            graph,
        } => (
            tr!(
                "“{graph}” is hidden because the plugin {plugin} is turned off.",
                graph = graph,
                plugin = plugin
            ),
            graph,
            Some((plugin, plugin_id)),
        ),
        HiddenGraph::Dropped { plugin } => (
            tr!(
                "The graph you picked last is gone because the plugin {plugin} no longer adds it.",
                plugin = plugin
            ),
            plugin,
            None,
        ),
    };
    let turn_on = turn_on.map(|(plugin, id)| {
        button(text(tr!("Turn On")).size(ts::SMALL))
            .style(theme::secondary_button)
            .padding([3, 10])
            .on_press(super::heard::said_to(
                tr!("Turn On"),
                &plugin,
                Message::Plugin(PluginMsg::SetEnabled(id, true)),
            ))
    });
    let dismiss = button(crate::glyph::icon(
        crate::glyph::Glyph::Close,
        theme::dim(),
        10.0,
    ))
    .style(theme::toolbar_button)
    .padding([4, 6])
    .on_press(super::heard::said_to(
        tr!("Dismiss"),
        &item,
        Message::Plugin(PluginMsg::ForgetHiddenGraph),
    ));
    Some(
        row![text(said).size(ts::CAPTION).color(theme::fg()).width(Fill),]
            .extend(turn_on.map(Into::into))
            .push(super::toolbar::tip_at(
                dismiss,
                tr!("Dismiss"),
                None,
                iced::widget::tooltip::Position::Bottom,
            ))
            .spacing(8)
            .align_y(iced::Center)
            .into(),
    )
}

/// A graph page's own icon: the one the strip opens it by.
fn graph_glyph(overlay: Option<crate::Overlay>) -> Glyph {
    match overlay {
        Some(crate::Overlay::ProjectCalls) | None => Glyph::Network,
        Some(crate::Overlay::ProjectImports) => Glyph::ImportGraph,
        Some(crate::Overlay::ProjectTypes) => Glyph::TypeMap,
        Some(crate::Overlay::ProjectMaps) => Glyph::ProjectMaps,
    }
}

/// What a graph page says where it has nothing to draw or to list: its
/// icon over a title — and, where something went wrong, why under that. In
/// the middle of the page, map or list ([`sidebar::page_empty_state`], as
/// every page with nothing in it is drawn): a line of dim words in the
/// page's corner read as a stray label, not as all the page had to say.
/// Nothing to press: what a graph waits for is asked for unasked.
struct Nothing {
    glyph: Glyph,
    title: String,
    more: String,
    /// Said of a wait ([`Nothing::waiting`]).
    wait: bool,
}

impl Nothing {
    fn of(overlay: Option<crate::Overlay>, title: impl Into<String>) -> Self {
        Self {
            glyph: graph_glyph(overlay),
            title: title.into(),
            more: String::new(),
            wait: false,
        }
    }

    /// What the graph is being read or built from, not what it lacks: said
    /// only once the wait has lasted ([`super::late::late`]) — a graph
    /// laid out in a moment drew its icon and its "Laying Out…" for that
    /// moment, every time one opened.
    fn waiting(mut self) -> Self {
        self.wait = true;
        self
    }

    /// A search that found none of what is there.
    fn found() -> Self {
        Self {
            glyph: Glyph::Search,
            ..Self::of(None, tr!("No Matches"))
        }
    }

    fn more(mut self, more: impl Into<String>) -> Self {
        self.more = more.into();
        self
    }

    fn view<'a>(self) -> Element<'a, Message> {
        let said = super::sidebar::page_empty_state(self.glyph, &self.title, &self.more);
        if self.wait {
            // One wait, whichever stage of it is named.
            super::late::late("graph", said)
        } else {
            said
        }
    }
}

/// Why `overlay`'s graph has nothing in it, where it has nothing: what it
/// waits for, or what was not found. One answer for its map and its list —
/// the Type Graph's map said "Nothing to show." of an API index its list
/// said was not built.
///
/// A graph empty while the project is still read, or while what it is
/// made from is built, is no finding: only a build over the whole of it
/// says there is none.
fn nothing_in(app: &App, overlay: crate::Overlay) -> Option<Nothing> {
    use crate::Overlay;
    let say = |title: &str| Nothing::of(Some(overlay), title);
    let wait = |title: &str| say(title).waiting();
    let indexing = app.scanning || app.proj.indexing;
    Some(match overlay {
        Overlay::ProjectImports => {
            if !app.proj.import_graph.is_empty() {
                return None;
            }
            // Imports are resolved by the import job, after the index.
            let work = &app.proj.import_work;
            if indexing {
                wait(tr!("Indexing the Project…"))
            } else if work.running || !work.pending.is_empty() {
                wait(tr!("Resolving Imports…"))
            } else {
                say(tr!("No Imports Found"))
            }
        }
        Overlay::ProjectCalls => {
            if !app.proj.project_calls.graph.is_empty() {
                return None;
            }
            // The graph is linked from the symbol index.
            if app.proj.project_calls.building {
                wait(tr!("Building the Call Graph…"))
            } else if indexing {
                wait(tr!("Indexing the Project…"))
            } else if documents_alone(app) {
                say(tr!("No Sections Found"))
            } else {
                say(tr!("No Functions Found"))
            }
        }
        Overlay::ProjectTypes => {
            if !app.proj.type_graph.is_empty() {
                return None;
            }
            // Said for what it is: the graph is drawn from the API index,
            // and an index never built is no project without types — it
            // said "No types found" of a project of a thousand.
            let never_built = app.proj.docs.generation == 0;
            // The index is asked of Clew's server as the graph opens, and
            // again by itself whenever one may be had
            // (`App::feed_type_graph`): no button here builds it. A server
            // up and not yet heard from is asked the moment it is.
            let server = &app.server;
            if app.docs_loading() || (never_built && server.is_up() && !server.ready) {
                wait(tr!("Building the API Index…"))
            } else if indexing {
                wait(tr!("Indexing the Project…"))
            } else if never_built && !server.is_up() {
                // Why the graph needs the server was said under this: a
                // sentence more than the page's news. Why the server is
                // not there is news, where the window knows.
                say(tr!("The Server Isn't Running"))
                    .more(app.handshake_failure.as_deref().unwrap_or_default())
            } else if never_built {
                // Asked for, and refused: in the server's words.
                say(tr!("Couldn't Build the API Index"))
                    .more(app.proj.docs.failed.as_deref().unwrap_or_default())
            } else {
                say(tr!("No Types Found"))
            }
        }
        Overlay::ProjectMaps => {
            if app.selected_map_index().is_some() {
                return None;
            }
            if let Some(e) = &app.proj.maps_error {
                say(tr!("Couldn't Read the Project's Graphs")).more(e.as_str())
            } else if app.proj.maps_building || app.scanning {
                wait(tr!("Reading the Project's Graphs…"))
            } else {
                say(tr!("No Graphs for This Project"))
            }
        }
    })
}

/// Whether what the project's index holds is its documents' alone.
fn documents_alone(app: &App) -> bool {
    let mut files = app.proj.symbol_index_by_file.keys().peekable();
    files.peek().is_some() && files.all(|file| crate::highlight::is_document(file))
}

/// What the map says where none is drawn: a plugin's word on its own
/// graph, why the graph itself is empty ([`nothing_in`]), or what a graph
/// with something in it still waits for.
fn nothing_on_map(app: &App, overlay: Option<crate::Overlay>) -> Nothing {
    use crate::app::plugins::PluginMapStatus;
    let say = |title: &str| Nothing::of(overlay, title);
    let wait = |title: &str| say(title).waiting();
    if app.proj.project.is_none() {
        // Not "Nothing to Show", which reads as a project with nothing in
        // it.
        return say(tr!("Open a Project to See Its Graph"));
    }
    let plugin = (overlay == Some(crate::Overlay::ProjectMaps))
        .then(|| app.plugin_map_status())
        .flatten();
    match &plugin {
        // A plugin's graph, asked of the plugin: the list says whose. It
        // reads the files itself, so Clew's own indexing is not its news.
        Some(PluginMapStatus::Building) => return wait(tr!("Building This Graph…")),
        // What it answered in its own words instead of its graph, as a
        // command's answer is: not "could not be built" — nor "Indexing
        // The Project…", said over it while Clew indexed.
        Some(PluginMapStatus::Said(said)) => return say(said),
        _ => {}
    }
    if overlay == Some(crate::Overlay::ProjectMaps) && app.proj.maps_building {
        // Not "Nothing to Show" while they are still being read: the graph
        // picked is the last one read.
        return wait(tr!("Reading the Project's Graphs…"));
    }
    if let Some(nothing) = overlay.and_then(|overlay| nothing_in(app, overlay)) {
        return nothing;
    }
    if overlay == Some(crate::Overlay::ProjectCalls) && app.proj.project_calls.building {
        wait(tr!("Building the Call Graph…"))
    } else if app.scanning || app.proj.indexing {
        wait(tr!("Indexing the Project…"))
    } else if app.proj.graph_layout_pending {
        // Laid out off the UI thread (`App::refresh_graph_layout`).
        wait(tr!("Laying Out the Graph…"))
    } else if overlay == Some(crate::Overlay::ProjectCalls) {
        // Functions, and no call between two of them: not "Nothing To
        // Show", which read as a project without any.
        if documents_alone(app) {
            say(tr!("No Section Refers to Another"))
        } else {
            say(tr!("No Function Calls Another"))
        }
    } else if plugin == Some(PluginMapStatus::Built) {
        // Whose empty graph it is, as the list says: "Nothing to Show"
        // read as Clew's own finding.
        say(tr!("The Plugin Found Nothing to Draw"))
    } else {
        say(tr!("Nothing to Show"))
    }
}

/// The node-link map: a force-directed canvas plus a legend.
pub(crate) fn graph_map_view(app: &App) -> Element<'_, Message> {
    let overlay = app.proj.overlay;
    // A map of tables is drawn as tables.
    if overlay == Some(crate::Overlay::ProjectMaps)
        && let Some(at) = app.selected_map_index()
        && let Some(map) = app.proj.maps.get(at)
        && super::schema::is_tables(map)
    {
        return super::schema::schema_view(app, map, at);
    }
    // What the page says in place of a map it has none of: asked for only
    // where none is drawn.
    let nothing = || nothing_on_map(app, overlay).view();
    // A plugin's graph that failed says why, and what to do, here: "Switch
    // to List to see why" sent the reader to another view for both.
    let failed = match app.plugin_map_status() {
        Some(crate::app::plugins::PluginMapStatus::Failed(why))
            if overlay == Some(crate::Overlay::ProjectMaps) =>
        {
            Some(why)
        }
        _ => None,
    };
    let drawn = app
        .proj
        .graph_layout
        .as_ref()
        .is_some_and(|l| !l.nodes.is_empty());
    if let Some(why) = &failed
        && !drawn
    {
        return container(plugin_graph_failure(app, why, false))
            .padding(8)
            .width(Fill)
            .height(Fill)
            .into();
    }
    let Some(layout) = &app.proj.graph_layout else {
        return nothing();
    };
    if layout.nodes.is_empty() {
        return nothing();
    }
    let Some(kind) = overlay else {
        return nothing();
    };
    let map = iced::widget::canvas::Canvas::new(
        GraphCanvas::new(
            layout,
            app.proj.graph_layout_rev,
            kind,
            true,
            app.graph_3d,
            app.graph_spin,
        )
        .with_heat(
            app.graph_heat
                .then_some(app.proj.churn.as_deref())
                .flatten(),
            app.proj.churn_rev,
        )
        .with_visited(Some(trace_files(app)), app.debug.trace_rev)
        .with_fit(app.graph_fit_rev)
        .with_search(
            &app.graph_search,
            &app.graph_matches(),
            app.graph_found,
            app.graph_focus_rev,
        )
        .with_pick(app.proj.graph_pick.as_ref())
        .with_panel(node_panel_fits(app)),
    )
    .width(Fill)
    .height(Fill);
    // Clipped to its frame: a canvas draws where its geometry says, and a
    // map zoomed in drew its edges over the header above it.
    let map = super::clipped::Clipped::new(map);
    // Its nodes have a code of jump mode's each, those whose names show.
    let map = super::jump::spots(map, layout.nodes.len());
    match failed {
        // The last build that worked, drawn under why the next did not.
        Some(why) => column![
            container(plugin_graph_failure(app, &why, true)).padding(8),
            map
        ]
        .into(),
        None => map,
    }
}

/// A distinct base colour per graphed language (see `theme::language_hue`).
pub(crate) fn lang_dot_color(lang: Option<&str>) -> iced::Color {
    theme::language_hue(lang)
}

/// Shade a node's language colour by its *hierarchy* depth (0 = a root / entry
/// point that nothing imports, 1 = deepest). The hue is kept (so language stays
/// legible), and the paleness tracks depth: **roots are the full, rich language
/// colour** (entry points like main.rs stand out) while **deeper nodes fade
/// paler** — desaturated and lifted toward white. Being structural, the colour
/// stays stable as the graph rotates (unlike a camera-depth fog).
fn hier_shade(base: iced::Color, depth: f32) -> iced::Color {
    let t = depth.clamp(0.0, 1.0);
    let sat = 1.0 - 0.65 * t; // root full-saturation → deep toward grey
    let lum = 0.2126 * base.r + 0.7152 * base.g + 0.0722 * base.b;
    let desat = |c: f32| lum + (c - lum) * sat; // toward grey
    // The lightness axis fades deep nodes *away from the background* so they
    // recede yet stay visible: toward white on the dark canvas, toward a light
    // grey on the light one (never all the way to the near-white background).
    let (target, lift) = if theme::is_light() {
        (0.78, 0.62 * t)
    } else {
        (1.0, 0.55 * t)
    };
    let chan = |c: f32| {
        let d = desat(c);
        (d + (target - d) * lift).clamp(0.0, 1.0)
    };
    iced::Color::from_rgb(chan(base.r), chan(base.g), chan(base.b))
}

/// Ease-in-out ramp from 0 (at/below `e0`) to 1 (at/above `e1`).
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The next layout revision (see [`GraphCanvas::rev`]): process-wide, so two
/// layouts — of two projects, two windows, the overlay and the overview map —
/// never share one.
pub(crate) fn next_layout_rev() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The node-link map. It drives its own redraws while it moves (the physics
/// cooling, a drag, the 3D idle spin): `tick` asks for the next frame only
/// then, and a settled map asks for none.
pub(crate) struct GraphCanvas<'a> {
    pub(crate) layout: &'a crate::graphlayout::Layout,
    /// The revision of `layout`'s content (see [`next_layout_rev`]), bumped
    /// wherever the app installs or edits one — a rebuild of the same shape
    /// with other edges, cycle rings re-marked in place. The node-set
    /// signature decides when to RESEED the simulation; this decides when
    /// the cached scene is stale, which a same-shaped change used to leave
    /// drawn with the old edges and rings until the pointer happened to
    /// hover a node.
    pub(crate) rev: u64,
    pub(crate) kind: crate::Overlay,
    /// Whether a wheel-scroll zooms (and is captured). True for the full-screen
    /// graph modal; false for the small map embedded in the scrollable Overview
    /// page, where capturing scroll would trap the page and hide the prose below.
    pub(crate) scroll_zooms: bool,
    /// Render/interact in 3D (orbit + perspective + depth) when true, else as a
    /// flat 2D plane (pan, no rotation, uniform depth).
    pub(crate) is_3d: bool,
    /// Whether the idle auto-spin is running (3D only).
    pub(crate) spin: bool,
    /// Heat: colour every node by how often its file changed (see
    /// [`crate::Churn::heat_of`]) instead of by language; `None` colours by
    /// language.
    pub(crate) heat: Option<&'a crate::Churn>,
    /// The generation of `heat`'s data (and whether heat is on): part of the
    /// scene cache's key, so a new history or a toggle repaints the map.
    pub(crate) paint_rev: u64,
    /// The files the last debug run stopped in: their nodes are ringed, so
    /// the path the program actually took shows on the map.
    pub(crate) visited: Option<std::sync::Arc<std::collections::HashSet<std::path::PathBuf>>>,
    /// The generation of `visited`: part of the scene cache's key.
    pub(crate) visited_rev: u64,
    /// Bumped to put the camera back where it starts (`GraphMsg::FitView`).
    pub(crate) fit_rev: u64,
    /// The map's search, while one is typed: what it lit.
    pub(crate) lit: Option<Lit>,
    /// Bumped to send the camera to the search's node in focus, or back
    /// over the whole map once the search is cleared.
    pub(crate) focus_rev: u64,
    /// The node the app has picked — the one the row over the map names —
    /// when the app keeps the pick ([`GraphCanvas::with_pick`]); else the
    /// map keeps its own.
    pub(crate) pick: Option<Option<usize>>,
    /// The picked node's panel stands over the map's right side, or will
    /// once one is picked ([`GraphCanvas::with_panel`]): a node the camera
    /// is sent to is brought to the middle of what the panel leaves.
    pub(crate) panel: bool,
}

impl<'a> GraphCanvas<'a> {
    pub(crate) fn new(
        layout: &'a crate::graphlayout::Layout,
        rev: u64,
        kind: crate::Overlay,
        scroll_zooms: bool,
        is_3d: bool,
        spin: bool,
    ) -> Self {
        Self {
            layout,
            rev,
            kind,
            scroll_zooms,
            is_3d,
            spin,
            heat: None,
            paint_rev: 0,
            visited: None,
            visited_rev: 0,
            fit_rev: 0,
            lit: None,
            focus_rev: 0,
            pick: None,
            panel: false,
        }
    }

    /// The picked node is shown in a panel over the map's right side
    /// (`node_panel`): the map keeps its size, and stays where it is at a
    /// click on one of its nodes. The camera goes to the node picked each
    /// time `focus_rev` moves on — one picked from the panel's rows, which
    /// may be off the screen — at the zoom it is seen at, to the middle
    /// of what the panel leaves; and to a node clicked where the panel
    /// will stand over it.
    pub(crate) fn with_panel(mut self, panel: bool) -> Self {
        self.panel = panel;
        self
    }

    /// The node the camera is sent to, and whether the search sent it: the
    /// one the search is on, else the one picked while its panel is beside
    /// the map.
    fn camera_on(&self) -> (Option<usize>, bool) {
        let n = self.layout.nodes.len();
        let found = self
            .lit
            .as_ref()
            .and_then(|lit| lit.focus)
            .filter(|&f| f < n);
        let picked = self.pick.flatten().filter(|&p| self.panel && p < n);
        match (picked, found) {
            (Some(p), Some(f)) if p != f => (Some(p), false),
            (_, Some(f)) => (Some(f), true),
            (picked, None) => (picked, false),
        }
    }

    /// Whether the picked node's panel is over the map now.
    fn beside(&self) -> bool {
        self.panel && self.pick.flatten().is_some()
    }

    /// Whether node `i`, picked now, would be under its panel: the panel
    /// is not open yet (open, nothing under it can be clicked) and the
    /// node is drawn where it will stand.
    fn covered(&self, state: &GraphState, bounds: iced::Rectangle, i: usize) -> bool {
        if !self.panel || self.pick.flatten().is_some() {
            return false;
        }
        self.project_all(bounds, state)
            .get(i)
            .is_some_and(|&(x, _, _, persp)| {
                let r = node_radius(self.layout.nodes[i].weight, persp);
                x + r > bounds.width - NODE_PANEL_COVER
            })
    }

    /// A node is being looked at — the search is on one, or one is picked
    /// with its panel open: the spin holds for it.
    fn inspecting(&self) -> bool {
        self.beside() || self.lit.as_ref().is_some_and(|lit| lit.focus.is_some())
    }

    /// Send the camera to `focus` — the node the search is on (`searched`)
    /// or one picked — or, with none, back over the whole map. A node
    /// picked is centred at the zoom it is seen at, and let go at it: the
    /// search's zoom is the search's. `aside`: its panel stands over the
    /// map's right side, and it is brought to the middle of the rest.
    fn go_to(&self, state: &mut GraphState, focus: Option<usize>, searched: bool, aside: bool) {
        state.zoom_target = if searched {
            state.zoom_target.max(FOCUS_ZOOM)
        } else if focus.is_some() || state.focus_picked {
            state.zoom_target
        } else {
            1.0
        };
        state.focus = focus;
        state.focus_picked = focus.is_some() && !searched;
        state.focus_aside = if focus.is_some() && aside {
            NODE_PANEL_COVER / 2.0
        } else {
            0.0
        };
        state.zoom_at = None;
        // How far the map was moved by hand is taken up by the framing,
        // which eases to the node: dropped at once, the map jumped back by
        // it before the camera set out.
        let (scale, pan) = (state.fit_scale.max(1e-3), state.moved_by());
        state.shift.0 -= pan.x / scale;
        state.shift.1 -= pan.y / scale;
        state.unmove();
    }

    /// Let go of the node the camera was sent to, the map about to be
    /// turned — by hand, or by its idle spin: the camera goes back over
    /// the whole map, which turns about its own middle as a map sent
    /// nowhere does. Sent to a node by a row of the panel, the camera kept
    /// it for its centre, and a drag swung the whole map round a file at
    /// its rim, half of it out of the frame.
    ///
    /// Not while the graph's middle is out of the frame: zoomed in on a
    /// node far from it, the camera turns about the node — back over a
    /// middle out of sight, a touch of the map took the node out of sight.
    fn let_go(&self, state: &mut GraphState, bounds: iced::Rectangle) {
        if state.focus.is_none() || state.pos.len() != self.layout.nodes.len() {
            return;
        }
        let (x, y, _, _) = Self::point_screen(middle_of(&state.pos), state);
        if !(0.0..=bounds.width).contains(&x) || !(0.0..=bounds.height).contains(&y) {
            return;
        }
        state.focus = None;
        state.focus_picked = false;
        state.focus_aside = 0.0;
    }

    /// Light the node `pick` names, the app's pick: the row over the map
    /// names it. The map lit its own last click, and the two parted — a
    /// search moved the row to another node, or cleared it, and the node
    /// clicked stayed lit. A pick that no longer names its node (the map
    /// laid out anew) lights nothing.
    pub(crate) fn with_pick(mut self, pick: Option<&crate::app::model::GraphPick>) -> Self {
        self.pick = Some(pick.and_then(|p| {
            self.layout
                .nodes
                .get(p.node)
                .filter(|n| n.label == p.label && n.file == p.file)
                .map(|_| p.node)
        }));
        self
    }

    /// The node picked: the app's, when it keeps the pick, else the map's
    /// own while its layout is the one it was picked on.
    fn picked(&self, state: &GraphState) -> Option<usize> {
        match self.pick {
            Some(pick) => pick,
            None => state
                .picked
                .filter(|&(_, sig)| sig == state.sig)
                .map(|(i, _)| i),
        }
    }

    /// Light what the search `query` finds — `matches`, the list its header
    /// counts (`App::graph_matches`: the Call Graph's adds the files of the
    /// functions it finds) — `found` being which of them (counted from 0,
    /// round) the camera goes to each time `focus_rev` moves on. The map
    /// matched labels on its own, and the two lists parted: "1 of 1" over a
    /// map with nothing lit, or the camera on one file and Open under the
    /// header naming another.
    pub(crate) fn with_search(
        mut self,
        query: &str,
        matches: &[usize],
        found: usize,
        focus_rev: u64,
    ) -> Self {
        self.focus_rev = focus_rev;
        if query.trim().is_empty() {
            return self;
        }
        let matches: Vec<usize> = matches
            .iter()
            .copied()
            .filter(|&i| i < self.layout.nodes.len())
            .collect();
        let n = self.layout.nodes.len();
        let focus = (!matches.is_empty()).then(|| matches[found % matches.len()]);
        let mut lit = Lit {
            found: vec![false; n],
            near: vec![false; n],
            focus,
            key: 0,
        };
        for &i in &matches {
            lit.found[i] = true;
        }
        if let Some(f) = focus {
            for &(a, b) in &self.layout.edges {
                if a == f && b < n {
                    lit.near[b] = true;
                } else if b == f && a < n {
                    lit.near[a] = true;
                }
            }
        }
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        (query.trim().to_lowercase(), focus).hash(&mut h);
        lit.key = h.finish() | 1;
        self.lit = Some(lit);
        self
    }

    /// Put the camera back where it starts each time `rev` moves on.
    pub(crate) fn with_fit(mut self, rev: u64) -> Self {
        self.fit_rev = rev;
        self
    }

    /// Ring the nodes of the files in `visited` (the last debug run's
    /// stops), `trace_rev` being their generation.
    pub(crate) fn with_visited(
        mut self,
        visited: Option<std::sync::Arc<std::collections::HashSet<std::path::PathBuf>>>,
        trace_rev: u64,
    ) -> Self {
        self.visited = visited.filter(|v| !v.is_empty());
        self.visited_rev = if self.visited.is_some() { trace_rev } else { 0 };
        self
    }

    /// Colour by change frequency: `heat` is the history to colour by (or
    /// `None` for language colours), `churn_rev` its generation.
    pub(crate) fn with_heat(mut self, heat: Option<&'a crate::Churn>, churn_rev: u64) -> Self {
        self.heat = heat;
        // Off is 0; on is the generation with a high bit, so a toggle at the
        // same generation still repaints.
        self.paint_rev = if heat.is_some() {
            churn_rev | (1 << 63)
        } else {
            0
        };
        self
    }
}

/// The colour of a node on the heat scale: the muted colour of unchanged
/// code, warming through the warning colour to the danger colour for the
/// most changed file.
pub(crate) fn heat_color(heat: f32) -> iced::Color {
    let t = heat.clamp(0.0, 1.0);
    if t <= 0.0 {
        theme::mix(theme::dim(), theme::fg_muted(), 0.5)
    } else if t < 0.5 {
        theme::mix(theme::fg_muted(), theme::warning(), t * 2.0)
    } else {
        theme::mix(theme::warning(), theme::danger(), (t - 0.5) * 2.0)
    }
}

/// Padding inside the canvas so node labels aren't clipped at the edges.
const GRAPH_PAD: f32 = 48.0;
/// Below this cooling factor the force simulation stops stepping.
const ALPHA_REST: f32 = 0.02;
/// The speed (world units a simulated second, the mean over the nodes)
/// under which a graph being settled unseen has stopped moving: a
/// hundredth of a pixel a frame.
const STILL_SPEED: f32 = 0.3;
/// How many frames in a row it has to be that still.
const STILL_FRAMES: usize = 20;

/// How far a press may move and still be a click, not a drag.
const CLICK_SLOP: f32 = 5.0;
/// A label opacity this close to its target counts as arrived.
const LABEL_EPS: f32 = 0.004;
/// How much room past the right edge a label moved to its node's left
/// needs before it goes back to the right (px).
const LABEL_SIDE_SLACK: f32 = 24.0;
/// How far (px) outside every disc a click may land and still pick the
/// nearest node, so tiny discs stay easy to hit.
const HIT_SLOP: f32 = 16.0;
/// How far past its disc the pointer may stray from the node holding the
/// spin before letting it go.
const HOLD_SLACK: f32 = 28.0;
/// The middle of the graph as it stands: of the box round its nodes. What
/// the camera turns about.
fn middle_of(pos: &[crate::graphlayout::V3]) -> crate::graphlayout::V3 {
    std::array::from_fn(|axis| {
        let (lo, hi) = pos.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| {
            (lo.min(p[axis]), hi.max(p[axis]))
        });
        if pos.is_empty() { 0.0 } else { (lo + hi) / 2.0 }
    })
}

/// The longest a frame may turn the camera by: a late frame turns it as far
/// as the time that passed, so the spin keeps its pace through it — but a
/// map drawn again after a pause does not leap.
const MAX_TURN_DT: f32 = 0.25;
/// Idle spin speed (radians per second, 3D only).
const SPIN_RATE: f32 = 0.10;
/// How much of itself what a search did not light keeps.
const DIMMED: f32 = 0.22;

/// The ring round the node the camera is on: how far past the disc the
/// middle of its line runs, and how wide the line is. Close on the disc —
/// a hair of the map between them — where it stood 3.5 off it, a circle
/// the node's own edges ran through.
const FOCUS_RING: (f32, f32) = (2.0, 2.0);
/// The ring round a node a search found, as [`FOCUS_RING`] is given.
const FOUND_RING: (f32, f32) = (1.7, 1.4);
/// The ring round a node the last debug run stopped in.
const VISITED_RING: (f32, f32) = (2.5, 1.6);
/// The ring round a file in an import cycle.
const CYCLE_RING: (f32, f32) = (1.5, 1.3);
/// How far the camera zooms in, at least, on the node a search found.
const FOCUS_ZOOM: f32 = 2.4;

/// Which kind of drag is in progress on the map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Drag {
    None,
    /// Orbiting the camera (3D, press began on empty space).
    Orbit,
    /// Moving the view: a press on empty space in 2D, or one with Alt held
    /// anywhere, in 2D or 3D.
    Pan,
    /// Moving a single node, pinned to the cursor while the rest reacts. The
    /// second field is the signature of the node set the index belongs to: a
    /// layout replaced mid-drag must not have its node `i` opened or moved.
    Node(usize, u64),
}

/// Camera distance and focal length for the perspective projection, in world
/// units. `CAM` sits behind the graph looking at the origin; both comfortably
/// exceed the graph's radius so no node crosses behind the camera.
const CAM: f32 = 2400.0;
const FOCAL: f32 = 2400.0;

/// What the cached scene was drawn for: the hovered node, the theme's
/// revision, the layout's revision, the paint's (heat) revision and the
/// visited set's (trace) revision.
type SceneKey = (Option<usize>, u64, u64, u64, u64, u64);

/// Live 3D-simulation + orbit camera + interaction state, persisted by the
/// canvas widget across frames. The force sim and the camera both run here
/// (stepped each `RedrawRequested` while anything moves), so every graph
/// animates in 3D, can spin, and its nodes can be grabbed and moved.
pub(crate) struct GraphState {
    /// Node positions/velocities in 3D world space. Empty until seeded for the
    /// current node set; a rebuilt graph (new `sig`) reseeds.
    pos: Vec<crate::graphlayout::V3>,
    vel: Vec<crate::graphlayout::V3>,
    sig: u64,
    /// The layout revision (`GraphCanvas::rev`) the last tick ran on.
    rev: u64,
    /// Cooling factor for the physics; decays over time so the layout settles.
    alpha: f32,
    last_frame: Option<std::time::Instant>,
    /// Orbit camera: yaw (around Y), pitch (around X), and a zoom multiplier.
    yaw: f32,
    pitch: f32,
    zoom: f32,
    /// Projection fit, recomputed from the graph's radius (which is
    /// rotation-invariant, so spinning doesn't make it pulse): world → screen is
    /// `raw2d * fit_scale + fit_off`.
    fit_scale: f32,
    fit_off: (f32, f32),
    /// How far the flat map was moved by hand, in screen pixels. It is the
    /// flat map's alone: in 3D the camera centres the graph again.
    pan: iced::Vector,
    /// How far the 3D map was moved by hand (Alt+drag), in screen pixels:
    /// its own, as `pan` is the flat map's, each fading out as the picture
    /// switches to the other mode and back in as it returns.
    pan_3d: iced::Vector,
    /// The modifier keys held: Alt makes a drag move the map.
    mods: iced::keyboard::Modifiers,
    /// Per-node label opacity, eased each frame toward `label_target` (depth
    /// fade × whether decluttering keeps it). Animating this — rather than
    /// deciding draw/skip per frame — means labels cross-fade instead of
    /// popping as the graph rotates. Empty until seeded for the current nodes.
    label_alpha: Vec<f32>,
    label_target: Vec<f32>,
    /// Per-node label width as drawn (see `graph_labels::label_width`),
    /// measured once per node set.
    label_w: Vec<f32>,
    drag: Drag,
    /// Distance dragged since press — a tiny total means "click", not a drag.
    moved: f32,
    /// Last absolute cursor position while dragging.
    last_cursor: iced::Point,
    /// The camera still turns: the idle spin is on, or a fling or a spin
    /// that was just switched off has not come to rest.
    spinning: bool,
    /// A 3D → 2D switch is still relaxing depth toward the plane.
    flattening: bool,
    /// Turn rates of the camera, radians per second: what a released orbit
    /// flings it with, easing toward the idle spin (or to rest).
    yaw_vel: f32,
    pitch_vel: f32,
    /// The idle spin's rate as the turn eases toward it: itself eased in
    /// (`LEAD_TAU`), so a spin starting or stopping builds its acceleration
    /// from nought instead of jumping to it.
    spin_goal: f32,
    /// The camera angles at the last tick, for the rate an orbit drag turns.
    last_yaw: f32,
    last_pitch: f32,
    /// How 3D the picture is drawn: 1 in 3D, 0 flat, between while a switch
    /// eases from `dim_from` to the mode asked for (`dim_3d`), `dim_t` of
    /// the way there.
    dim: f32,
    dim_from: f32,
    dim_t: f32,
    dim_3d: bool,
    /// The zoom the wheel asked for; `zoom` eases to it. In 2D the point
    /// under the pointer (`zoom_at`, from the middle) stays put.
    zoom_target: f32,
    zoom_at: Option<iced::Vector>,
    /// The zoom's rate of change, in log space per second.
    zoom_vel: f32,
    /// What the camera looks at, and the scale that fits the graph in the
    /// frame (before the zoom): eased to where the graph is, so neither
    /// jumps as it settles, grows a depth or flattens.
    center: crate::graphlayout::V3,
    fit_base: f32,
    /// Where, at a scale of one, the middle of the picture is off the
    /// camera's centre: a 3D camera at rest centres what it shows by it.
    shift: (f32, f32),
    /// How fast `shift` is moving: it rides a spring, so a re-centring
    /// starts from rest.
    shift_vel: (f32, f32),
    /// Where the spring takes `shift`: its target, eased in (`LEAD_TAU`),
    /// so a re-centring builds its acceleration from nought.
    shift_goal: (f32, f32),
    /// The framing has not caught up with the graph yet.
    framing: bool,
    /// Which side of its node each label is drawn on: 0 right, 1 left,
    /// eased, so a label that must change sides cross-fades.
    label_side: Vec<f32>,
    label_side_target: Vec<f32>,
    /// Something changed the picture since the last tick (camera, zoom, pan,
    /// a dragged node), so the next tick must recompute.
    dirty: bool,
    /// The bounds and hovered node the last tick computed for.
    last_bounds: iced::Size,
    last_hover: Option<usize>,
    /// The node the pointer rests on, which holds the spin: the camera
    /// eases to a stop so it can be read, and turns again once the pointer
    /// leaves it. Kept while the pointer stays near it — it drifts on a
    /// little as the turn slows.
    hold: Option<usize>,
    /// The node the search sent the camera to: it is centred and zoomed
    /// on, and holds the spin, until the search moves on or is cleared.
    focus: Option<usize>,
    /// The `GraphCanvas::focus_rev` the camera last went by.
    focus_rev: u64,
    /// The camera is on a node picked, not one the search found: let go,
    /// it keeps its zoom.
    focus_picked: bool,
    /// How far left of the map's middle the node the camera is on is
    /// held, in pixels: half of what its panel stands over, so the node is
    /// in the middle of the rest (`GraphCanvas::go_to`). Kept until the
    /// camera is sent again: the panel put away moves nothing.
    focus_aside: f32,
    /// The search the cached scene and labels were laid out for.
    lit_key: u64,
    /// The node clicked once (its index, under the layout signature it was
    /// clicked in): a click on it again opens it.
    picked: Option<(usize, u64)>,
    /// The `GraphCanvas::fit_rev` the camera was last put back at.
    fit_rev: u64,
    /// The scene minus the hovered node, re-tessellated only when it changes.
    scene: iced::widget::canvas::Cache,
    /// What `scene` was drawn for: the hovered node, the theme revision and
    /// the layout revision.
    scene_key: std::cell::Cell<Option<SceneKey>>,
}

impl Default for GraphState {
    fn default() -> Self {
        GraphState {
            pos: Vec::new(),
            vel: Vec::new(),
            sig: 0,
            rev: 0,
            alpha: 0.0,
            last_frame: None,
            yaw: 0.6,
            pitch: 0.35,
            zoom: 1.0,
            fit_scale: 1.0,
            fit_off: (0.0, 0.0),
            pan: iced::Vector::new(0.0, 0.0),
            pan_3d: iced::Vector::new(0.0, 0.0),
            mods: iced::keyboard::Modifiers::empty(),
            label_alpha: Vec::new(),
            label_target: Vec::new(),
            label_w: Vec::new(),
            drag: Drag::None,
            moved: 0.0,
            last_cursor: iced::Point::new(0.0, 0.0),
            spinning: false,
            flattening: false,
            yaw_vel: 0.0,
            pitch_vel: 0.0,
            spin_goal: 0.0,
            last_yaw: 0.6,
            last_pitch: 0.35,
            dim: 1.0,
            dim_from: 1.0,
            dim_t: 1.0,
            dim_3d: true,
            zoom_target: 1.0,
            zoom_at: None,
            zoom_vel: 0.0,
            center: [0.0; 3],
            fit_base: 0.0,
            shift: (0.0, 0.0),
            shift_vel: (0.0, 0.0),
            shift_goal: (0.0, 0.0),
            framing: false,
            label_side: Vec::new(),
            label_side_target: Vec::new(),
            dirty: true,
            last_bounds: iced::Size::ZERO,
            last_hover: None,
            hold: None,
            focus: None,
            focus_rev: 0,
            focus_picked: false,
            focus_aside: 0.0,
            lit_key: 0,
            picked: None,
            fit_rev: 0,
            scene: iced::widget::canvas::Cache::new(),
            scene_key: std::cell::Cell::new(None),
        }
    }
}

impl GraphState {
    /// Mark the picture changed: the next tick recomputes and the cached
    /// scene is redrawn.
    fn touch(&mut self) {
        self.dirty = true;
        self.scene.clear();
    }

    /// How far the map stands from where the camera frames it, moved there
    /// by hand: the flat map's pan and the 3D one's, by how flat the
    /// picture is.
    fn moved_by(&self) -> iced::Vector {
        let e = self.dim;
        iced::Vector::new(
            self.pan.x * (1.0 - e) + self.pan_3d.x * e,
            self.pan.y * (1.0 - e) + self.pan_3d.y * e,
        )
    }

    /// Put the map back where the camera frames it, in 2D and in 3D.
    fn unmove(&mut self) {
        self.pan = iced::Vector::new(0.0, 0.0);
        self.pan_3d = iced::Vector::new(0.0, 0.0);
    }
}

/// Whether the map has come to rest: nothing is being dragged, the physics
/// has cooled, the idle spin is off, a 2D flattening has finished and every
/// label has faded to where it is going. While this is false the canvas keeps
/// requesting frames; once it is true it stops, and a settled map costs
/// nothing until the next interaction.
pub(crate) fn graph_settled(st: &GraphState) -> bool {
    let arrived = |now: &[f32], to: &[f32]| {
        now.len() == to.len() && now.iter().zip(to).all(|(a, t)| (a - t).abs() <= LABEL_EPS)
    };
    st.drag == Drag::None
        && st.alpha <= ALPHA_REST
        && !st.spinning
        && !st.flattening
        && st.dim_t >= 1.0
        && st.zoom == st.zoom_target
        && !st.framing
        && arrived(&st.label_alpha, &st.label_target)
        && arrived(&st.label_side, &st.label_side_target)
}

/// How long a switch between 3D and 2D takes, in seconds.
const DIM_SECS: f32 = 0.6;
/// Time constants (seconds) things ease toward where they are going with:
/// the framing, a label's opacity and its side, and a camera's
/// turn rate toward the idle spin or rest (`TURN_TAU`, slow, so a fling
/// coasts) — pitch settling sooner.
/// The zoom spring's rate (per second): settled in about a quarter second.
const ZOOM_RATE: f32 = 18.0;
/// The re-centring spring's rate: settled in about half a second.
const SHIFT_RATE: f32 = 9.0;
const FRAME_TAU: f32 = 0.14;
const LABEL_TAU: f32 = 0.11;
/// Below this a label going out no longer holds one coming in where it is.
const LABEL_GONE: f32 = 0.05;
/// From this a label coming in is shown, and no longer waits.
const LABEL_SHOWN: f32 = 0.5;
const TURN_TAU: f32 = 0.55;
const PITCH_TAU: f32 = 0.3;
/// Up to this many nodes no label fades with depth; the fade is full
/// this many nodes past that.
const FADE_FREE_NODES: f32 = 6.0;
const FADE_FULL_NODES: f32 = 24.0;
/// The lead-in a camera's start or stop eases its target in by, so the
/// motion's acceleration builds from nought rather than jumping.
const LEAD_TAU: f32 = 0.09;
/// Turns of the spin, and tilts of the camera, the 3D framing is measured
/// at, and the room it leaves for a node's farthest falling between two of
/// them (cos of half the larger step, inverted, with a margin).
const SPIN_SAMPLES: usize = 24;
const TILT_SAMPLES: usize = 11;
const SPIN_SAMPLE_SLACK: f32 = 1.016;
/// How far the camera tilts up or down, in radians.
const PITCH_LIMIT: f32 = 1.45;
/// Fastest a fling turns the camera, radians per second.
const MAX_TURN: f32 = 8.0;
/// The camera's angles a switch to 3D swings to from flat.
const HOME_YAW: f32 = 0.6;
const HOME_PITCH: f32 = 0.35;

/// The share of the way to its target an eased value covers in `dt`
/// seconds with time constant `tau` — the same in any frame rate.
fn ease_step(dt: f32, tau: f32) -> f32 {
    1.0 - (-dt / tau).exp()
}

/// Ease in and out, for a move from one state to another (`t` from 0 to
/// 1): it starts and stops with no speed and no acceleration, and its
/// acceleration never jumps (the quintic "smootherstep").
fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// One step of `dt` seconds of a critically damped spring at `rate`: where
/// a value `x` off its rest, moving at `v`, is then, and how fast — solved
/// exactly, so it gathers speed from rest and settles without overshoot at
/// any frame rate.
fn spring(x: f32, v: f32, rate: f32, dt: f32) -> (f32, f32) {
    let decay = (-rate * dt).exp();
    let k = v + rate * x;
    ((x + k * dt) * decay, (v - rate * k * dt) * decay)
}

/// `a` wrapped into (−π, π]: the same turn of the camera.
fn wrap_angle(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let w = (a + PI).rem_euclid(TAU) - PI;
    if w <= -PI { w + TAU } else { w }
}

/// A radius that holds the graph, robust to a lone far-flung node: the
/// largest of `dists` (sorted), but no more than half again past the
/// 90th percentile, so one outlier cannot shrink the rest into a knot.
fn robust_extent(dists: &[f32]) -> f32 {
    let Some(&most) = dists.last() else {
        return 1.0;
    };
    let p90 = dists[((dists.len() - 1) as f32 * 0.9) as usize];
    most.min(p90 * 1.5).max(1.0)
}

/// A cheap signature of the node set, so a rebuilt graph (different nodes) is
/// reseeded rather than animated from stale positions.
fn layout_sig(layout: &crate::graphlayout::Layout) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |v: u64| h = (h ^ v).wrapping_mul(0x100000001b3);
    mix(layout.nodes.len() as u64);
    mix(layout.edges.len() as u64);
    for n in &layout.nodes {
        for b in n.label.bytes() {
            mix(b as u64);
        }
    }
    h
}

/// Rotate a world point by the camera's yaw (around Y) then pitch (around X).
fn rotate(p: crate::graphlayout::V3, yaw: f32, pitch: f32) -> crate::graphlayout::V3 {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let x1 = p[0] * cy + p[2] * sy;
    let z1 = -p[0] * sy + p[2] * cy;
    let y1 = p[1];
    let y2 = y1 * cp - z1 * sp;
    let z2 = y1 * sp + z1 * cp;
    [x1, y2, z2]
}

/// On-screen radius of a node of `weight` at perspective factor `persp`.
fn node_radius(weight: f32, persp: f32) -> f32 {
    ((2.6 + weight.sqrt() * 1.25) * (0.6 + 0.55 * persp)).max(1.2)
}

/// A node as drawn, for hit-testing: its disc and its place in the draw order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Disc {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) r: f32,
    /// Camera depth (larger = nearer); discs are drawn far → near.
    pub(crate) depth: f32,
    pub(crate) index: usize,
}

/// Draw order: by depth, far first; equal depths (all of them, in 2D) in
/// index order. Later in this order = painted on top.
fn draw_order(a: &Disc, b: &Disc) -> std::cmp::Ordering {
    a.depth
        .partial_cmp(&b.depth)
        .unwrap_or(std::cmp::Ordering::Equal)
        .then(a.index.cmp(&b.index))
}

/// The node a click at `cursor` means: of the discs under it, the one painted
/// on top; with none under it, the nearest within [`HIT_SLOP`] of its edge
/// (on a tie, again the one on top).
///
/// The old test took the node nearest the *camera* within 22 px of the cursor,
/// never the one nearest the cursor; in 2D, where every depth is equal, that
/// was the lowest index while drawing puts the highest on top — so a click
/// opened the node underneath the one you saw.
pub(crate) fn pick_node(cursor: iced::Point, discs: &[Disc]) -> Option<usize> {
    let dist = |d: &Disc| ((d.x - cursor.x).powi(2) + (d.y - cursor.y).powi(2)).sqrt();
    if let Some(top) = discs
        .iter()
        .filter(|d| dist(d) <= d.r)
        .max_by(|a, b| draw_order(a, b))
    {
        return Some(top.index);
    }
    discs
        .iter()
        .filter(|d| dist(d) <= d.r + HIT_SLOP)
        .min_by(|a, b| {
            (dist(a) - a.r)
                .partial_cmp(&(dist(b) - b.r))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(draw_order(b, a))
        })
        .map(|d| d.index)
}

impl GraphCanvas<'_> {
    /// Untransformed auto-fit pixel position of node `i` — the fallback used for
    /// the first frame before the live sim has seeded.
    fn node_fit(&self, i: usize, bounds: iced::Rectangle) -> iced::Point {
        let n = &self.layout.nodes[i];
        let w = (bounds.width - 2.0 * GRAPH_PAD).max(1.0);
        let h = (bounds.height - 2.0 * GRAPH_PAD).max(1.0);
        iced::Point::new(GRAPH_PAD + n.x * w, GRAPH_PAD + n.y * h)
    }

    /// Perspective-project a rotated point to raw 2D (before the fit) plus its
    /// camera depth (`z`, larger = nearer) and perspective factor.
    fn project_view(p: crate::graphlayout::V3) -> (f32, f32, f32, f32) {
        let persp = FOCAL / (CAM - p[2]).max(FOCAL * 0.15);
        (p[0] * persp, p[1] * persp, p[2], persp)
    }

    /// Screen position of node `i`: the projection once seeded, else the
    /// static fallback. Returns `(x, y, depth, perspective)`.
    ///
    /// One projection for both modes, blended by how 3D the picture is
    /// (`dim`): in 3D the camera turns about the graph's centre with
    /// perspective and depth; flat, it looks straight on, orthographic, with
    /// the pan and one depth for all. Between, a switch is a camera move,
    /// never a jump.
    fn node_screen(
        &self,
        i: usize,
        bounds: iced::Rectangle,
        st: &GraphState,
    ) -> (f32, f32, f32, f32) {
        if st.pos.len() != self.layout.nodes.len() {
            let p = self.node_fit(i, bounds);
            return (p.x, p.y, 0.0, 1.0);
        }
        Self::point_screen(st.pos[i], st)
    }

    /// Where the point `p` of the graph's space is on screen, as
    /// [`Self::node_screen`] says of a node.
    fn point_screen(p: crate::graphlayout::V3, st: &GraphState) -> (f32, f32, f32, f32) {
        let e = st.dim;
        let q = [
            p[0] - st.center[0],
            p[1] - st.center[1],
            p[2] - st.center[2],
        ];
        let (rx, ry, z, persp3) = Self::project_view(rotate(q, st.yaw * e, st.pitch * e));
        // `project_view` scaled x and y by the perspective: undo the part a
        // flatter picture does not have.
        let persp = 1.0 + (persp3 - 1.0) * e;
        let (x, y) = (rx / persp3 * persp, ry / persp3 * persp);
        let pan = st.moved_by();
        (
            (x - st.shift.0) * st.fit_scale + st.fit_off.0 + pan.x,
            (y - st.shift.1) * st.fit_scale + st.fit_off.1 + pan.y,
            z * e,
            persp,
        )
    }

    /// Every node's projection, once.
    fn project_all(&self, bounds: iced::Rectangle, st: &GraphState) -> Vec<(f32, f32, f32, f32)> {
        (0..self.layout.nodes.len())
            .map(|i| self.node_screen(i, bounds, st))
            .collect()
    }

    /// The node under `cursor` (see [`pick_node`]).
    fn hit(&self, cursor: iced::Point, bounds: iced::Rectangle, st: &GraphState) -> Option<usize> {
        let discs: Vec<Disc> = self
            .project_all(bounds, st)
            .into_iter()
            .enumerate()
            .map(|(index, (x, y, depth, persp))| Disc {
                x,
                y,
                r: node_radius(self.layout.nodes[index].weight, persp),
                depth,
                index,
            })
            .collect();
        pick_node(cursor, &discs)
    }

    /// Move node `i` so it re-projects to `cursor`, keeping its current camera
    /// depth so a grab follows the pointer without jumping toward or away.
    fn drag_node_to(
        &self,
        i: usize,
        cursor: iced::Point,
        st: &GraphState,
    ) -> crate::graphlayout::V3 {
        // The inverse of `node_screen`, at the node's own depth.
        let e = st.dim;
        let (yaw, pitch) = (st.yaw * e, st.pitch * e);
        let c = st.center;
        let p = st.pos[i];
        let z2 = rotate([p[0] - c[0], p[1] - c[1], p[2] - c[2]], yaw, pitch)[2];
        let persp = 1.0 + (FOCAL / (CAM - z2).max(FOCAL * 0.15) - 1.0) * e;
        let scale = st.fit_scale.max(1e-3) * persp;
        let pan = st.moved_by();
        let x1 = (cursor.x - st.fit_off.0 - pan.x) / scale + st.shift.0 / persp;
        let y2 = (cursor.y - st.fit_off.1 - pan.y) / scale + st.shift.1 / persp;
        // Un-rotate (inverse pitch, then inverse yaw).
        let (sy, cy) = yaw.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        let y1 = y2 * cp + z2 * sp;
        let z1 = -y2 * sp + z2 * cp;
        [
            x1 * cy - z1 * sy + c[0],
            y1 + c[1],
            x1 * sy + z1 * cy + c[2],
        ]
    }

    /// The message that picks node `i` (see `GraphPick`), if it is part of
    /// this layout.
    pub(crate) fn pick_message(&self, i: usize) -> Option<Message> {
        node_pick(self.layout, self.kind, i)
            .map(|pick| Message::Graph(GraphMsg::Picked(Some(pick))))
    }

    /// The message that opens node `i`, if it is still part of this layout.
    pub(crate) fn open_message(&self, i: usize) -> Option<Message> {
        node_open_message(self.layout, self.kind, i)
    }

    /// Whether the idle spin turns the camera now: in 3D with the spin on,
    /// nothing grabbed, no node holding it, and none being looked at. (Not
    /// "the camera is on none": it is still on the last node it was sent
    /// to when that one is put down, and the map turns again — letting go
    /// of it as it sets off, `let_go`.)
    fn spins(&self, st: &GraphState) -> bool {
        self.is_3d && self.spin && st.drag == Drag::None && st.hold.is_none() && !self.inspecting()
    }

    /// The node holding the spin, the pointer being where `cursor` says and
    /// over `hovered`: the hovered node, or the one held still while the
    /// pointer stays within [`HOLD_SLACK`] of its disc — it drifts on as
    /// the turn slows, and letting go there turned the camera again,
    /// under the pointer, in a loop.
    fn hold_for(
        &self,
        st: &GraphState,
        hovered: Option<usize>,
        cursor: iced::advanced::mouse::Cursor,
        bounds: iced::Rectangle,
    ) -> Option<usize> {
        if st.drag != Drag::None {
            return None;
        }
        let at = cursor.position_in(bounds)?;
        if hovered.is_some() {
            return hovered;
        }
        let held = st.hold.filter(|&i| i < self.layout.nodes.len())?;
        let (x, y, _, persp) = self.project_all(bounds, st).get(held).copied()?;
        let r = node_radius(self.layout.nodes[held].weight, persp);
        let near = ((x - at.x).powi(2) + (y - at.y).powi(2)).sqrt() <= r + HOLD_SLACK;
        near.then_some(held)
    }

    /// Seed the simulation for the current node set, lifted into 3D with a
    /// deterministic z spread so the graph opens as a volume rather than a
    /// flat sheet, and run it to rest unseen ([`GraphCanvas::settle`]). Any
    /// drag in progress belonged to the old node set and ends.
    fn reseed(&self, st: &mut GraphState) {
        use crate::graphlayout::WORLD;
        let n = self.layout.nodes.len();
        st.pos = self
            .layout
            .nodes
            .iter()
            .enumerate()
            .map(|(i, nd)| {
                let z = (((i * 61) % 100) as f32 / 100.0 - 0.5) * WORLD * 0.8;
                [(nd.x - 0.5) * WORLD, (nd.y - 0.5) * WORLD, z]
            })
            .collect();
        st.vel = vec![[0.0; 3]; n];
        st.label_alpha = vec![0.0; n];
        st.label_target = vec![0.0; n];
        st.label_side = vec![0.0; n];
        st.label_side_target = vec![0.0; n];
        // A new graph is framed where it is, not eased in from the last, and
        // drawn in the mode asked for, not switched into it.
        st.fit_base = 0.0;
        let dim = if self.is_3d { 1.0 } else { 0.0 };
        st.dim = dim;
        st.dim_from = dim;
        st.dim_t = 1.0;
        st.dim_3d = self.is_3d;
        st.label_w = self
            .layout
            .nodes
            .iter()
            .map(|nd| super::graph_labels::label_width(&nd.label))
            .collect();
        st.alpha = 1.0;
        self.settle(st);
        st.last_frame = None;
        st.sig = layout_sig(self.layout);
        st.drag = Drag::None;
        st.moved = 0.0;
        // Nor is it seen through the last one's camera: a map that took
        // over another's place (the Overview's, after the Call Graph's)
        // kept its zoom and pan, and drew its nodes far outside its frame.
        // The node indices it pointed at belonged to the last set too.
        st.zoom = 1.0;
        st.zoom_target = 1.0;
        st.zoom_at = None;
        st.zoom_vel = 0.0;
        st.unmove();
        st.hold = None;
        st.picked = None;
        // But the search's node is this set's (`with_search` ran on this
        // layout): the camera goes to it. A search typed while the graph was
        // being laid out lit its match and left the camera over the whole
        // map — the focus it was sent had gone with the reseed.
        let (focus, searched) = self.camera_on();
        st.focus = focus;
        st.focus_picked = focus.is_some() && !searched;
        st.focus_aside = if focus.is_some() && self.beside() {
            NODE_PANEL_COVER / 2.0
        } else {
            0.0
        };
        if searched {
            st.zoom_target = FOCUS_ZOOM;
        }
        st.touch();
    }

    /// Run the simulation of a graph just seeded to rest, unseen: it opens
    /// where it will stay. Watched, the nodes drew about a third closer in
    /// the first third of a second and the framing caught up after them:
    /// every map shrank and grew back as it opened.
    ///
    /// Frame by frame as [`GraphCanvas::tick`] would have at 60 a second,
    /// the flat map's depth relaxing with it, so it rests where it did.
    fn settle(&self, st: &mut GraphState) {
        let n = st.pos.len();
        let k = crate::graphlayout::ideal_k(n);
        let frame = 1.0 / 60.0;
        let flatter = 1.0 - ease_step(frame, 1.0 / 7.0);
        let mut still = 0;
        while st.alpha > ALPHA_REST {
            let energy = crate::graphlayout::fr_step3(
                &mut st.pos,
                &mut st.vel,
                &self.layout.edges,
                None,
                k,
                st.alpha,
                frame * 4.0,
            );
            st.alpha = crate::graphlayout::cool(st.alpha, frame * 4.0);
            if !self.is_3d {
                for p in st.pos.iter_mut() {
                    p[2] *= flatter;
                }
                for v in st.vel.iter_mut() {
                    v[2] = 0.0;
                }
            }
            // Nothing moves any more: the rest of the cooling changes
            // nothing that shows. Still for a while, not for a frame — a
            // graph swinging back through its rest is still for one.
            still = if energy <= n as f32 * STILL_SPEED * STILL_SPEED {
                still + 1
            } else {
                0
            };
            if still >= STILL_FRAMES {
                break;
            }
        }
        st.alpha = st.alpha.min(ALPHA_REST);
        for v in st.vel.iter_mut() {
            *v = [0.0; 3];
        }
        if !self.is_3d {
            for p in st.pos.iter_mut() {
                p[2] = 0.0;
            }
        }
    }

    /// Advance the physics, camera and label fades by one frame, when anything
    /// is moving, and refit. Returns whether the map is still in motion (and so
    /// wants another frame) — `false` once it has settled, so a map at rest
    /// stops redrawing. Reseeds if the node set changed.
    fn tick(
        &self,
        st: &mut GraphState,
        bounds: iced::Rectangle,
        now: std::time::Instant,
        cursor: iced::advanced::mouse::Cursor,
    ) -> bool {
        use crate::graphlayout::WORLD;
        let n = self.layout.nodes.len();
        let opening = st.sig != layout_sig(self.layout) || st.pos.len() != n;
        if opening {
            self.reseed(st);
        } else if st.rev != self.rev {
            // The same nodes, other content (edges rebuilt, cycle rings
            // re-marked): redraw, and let the simulation relax onto the new
            // edges instead of keeping the old ones' equilibrium.
            st.alpha = st.alpha.max(0.3);
            st.touch();
        }
        st.rev = self.rev;
        // Frame time, as it passed: a map waking from rest, or drawn again
        // after it was out of sight, steps one frame, not the whole pause.
        let gap = st.last_frame.map(|t| now.duration_since(t).as_secs_f32());
        let dt = gap
            .filter(|&gap| gap <= 0.1)
            .unwrap_or(1.0 / 60.0)
            .clamp(0.004, 0.05);
        // The camera turns by the time that passed, a late frame's whole
        // gap: clamped as the physics step is, a slow frame slowed the spin
        // and the next caught up — a stutter, then a spin.
        let turn_dt = gap.unwrap_or(1.0 / 60.0).clamp(0.004, MAX_TURN_DT);
        st.last_frame = Some(now);

        // A switch between 3D and 2D: a camera move over `DIM_SECS`, from
        // wherever the last one had got to.
        if self.is_3d != st.dim_3d {
            if !self.is_3d && st.dim >= 0.999 {
                // The same view, by the shortest way round to face-on.
                st.yaw = wrap_angle(st.yaw);
            }
            if self.is_3d && st.dim <= 0.001 {
                // From flat: re-inflate the depth (2D collapsed it) and wake
                // the sim, so it opens into a volume again; the camera swings
                // to its home angles rather than wherever it was left.
                for (i, p) in st.pos.iter_mut().enumerate() {
                    p[2] = (((i * 61) % 100) as f32 / 100.0 - 0.5) * WORLD * 0.8;
                }
                st.alpha = st.alpha.max(0.7);
                st.yaw = HOME_YAW;
                st.pitch = HOME_PITCH;
            }
            st.dim_3d = self.is_3d;
            st.dim_from = st.dim;
            st.dim_t = 0.0;
            st.yaw_vel = 0.0;
            st.pitch_vel = 0.0;
            st.spin_goal = 0.0;
            st.touch();
        }
        let switching = st.dim_t < 1.0;
        if switching {
            st.dim_t = (st.dim_t + dt / DIM_SECS).min(1.0);
            let to = if self.is_3d { 1.0 } else { 0.0 };
            st.dim = st.dim_from + (to - st.dim_from) * ease_in_out(st.dim_t);
        }

        // A node held is pinned, and heats the map, once the grab has become
        // a drag: a click to pick it lasts frames, and the map moved under
        // the pointer while it did.
        let pinned = match st.drag {
            Drag::Node(i, sig) if sig == st.sig && i < n && st.moved >= CLICK_SLOP => Some(i),
            _ => None,
        };
        if pinned.is_some() {
            st.alpha = st.alpha.max(0.3);
        }

        // The node under the pointer holds the spin (see `GraphState::hold`).
        let hovered = cursor
            .position_in(bounds)
            .and_then(|c| self.hit(c, bounds, st));
        st.hold = self.hold_for(st, hovered, cursor, bounds);
        // The node held is the one shown as hovered — its label kept, drawn
        // on top — while the pointer strays near it.
        let hovered = hovered.or(st.hold);
        // The camera's turn: followed from the pointer while orbiting (its
        // rate measured, to fling with on release), else coasting toward the
        // idle spin — or to rest — so a spin starts, stops and hands over
        // from a fling without a jolt.
        if st.drag == Drag::Orbit {
            let follow = ease_step(dt, 0.04);
            let yaw_rate = (st.yaw - st.last_yaw) / dt;
            let pitch_rate = (st.pitch - st.last_pitch) / dt;
            st.yaw_vel += (yaw_rate.clamp(-MAX_TURN, MAX_TURN) - st.yaw_vel) * follow;
            st.pitch_vel += (pitch_rate.clamp(-MAX_TURN, MAX_TURN) - st.pitch_vel) * follow;
        } else {
            // The idle spin is the map's own turn too, as it sets off:
            // about its middle, not the node the camera was last sent to
            // and has put down.
            if self.spins(st) && st.spin_goal == 0.0 {
                self.let_go(st, bounds);
            }
            let spin = if self.spins(st) { SPIN_RATE } else { 0.0 };
            st.spin_goal += (spin - st.spin_goal) * ease_step(turn_dt, LEAD_TAU);
            if (st.spin_goal - spin).abs() < 1e-4 {
                st.spin_goal = spin;
            }
            st.yaw_vel += (st.spin_goal - st.yaw_vel) * ease_step(turn_dt, TURN_TAU);
            st.pitch_vel *= 1.0 - ease_step(turn_dt, PITCH_TAU);
            if st.yaw_vel.abs() < 1e-3 && st.spin_goal == 0.0 {
                st.yaw_vel = 0.0;
            }
            if st.pitch_vel.abs() < 1e-3 {
                st.pitch_vel = 0.0;
            }
            st.yaw += st.yaw_vel * turn_dt;
            let pitch = st.pitch + st.pitch_vel * turn_dt;
            st.pitch = pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT);
            if st.pitch != pitch {
                st.pitch_vel = 0.0;
            }
        }
        st.last_yaw = st.yaw;
        st.last_pitch = st.pitch;
        let turning = st.yaw_vel != 0.0 || st.pitch_vel != 0.0;
        st.spinning = turning || self.spins(st);

        // The zoom eases to where the wheel asked for; flat, about the
        // point under the pointer.
        let zooming = st.zoom != st.zoom_target;
        if zooming {
            let from = st.zoom;
            let to = st.zoom_target;
            // A critically damped spring, in log space (each step of the
            // wheel the same), solved exactly for the frame: it gathers
            // speed and settles without overshoot, at any frame rate.
            let (x, v) = spring((from / to).ln(), st.zoom_vel, ZOOM_RATE, dt);
            st.zoom_vel = v;
            if x.abs() < 1e-4 && st.zoom_vel.abs() < 1e-3 {
                st.zoom = to;
                st.zoom_vel = 0.0;
            } else {
                st.zoom = to * x.exp();
            }
            if let Some(at) = st.zoom_at.filter(|_| !self.is_3d) {
                let k = st.zoom / from;
                st.pan =
                    iced::Vector::new(at.x - (at.x - st.pan.x) * k, at.y - (at.y - st.pan.y) * k);
            }
            if st.zoom == to {
                st.zoom_at = None;
            }
        }

        st.flattening = !self.is_3d && st.pos.iter().any(|p| p[2].abs() > 0.5);
        let switching = switching || st.dim_t < 1.0;
        let physics = pinned.is_some() || st.alpha > ALPHA_REST;
        let resized = bounds.size() != st.last_bounds;
        let changed = st.dirty
            || physics
            || st.spinning
            || st.flattening
            || switching
            || zooming
            || st.framing
            || resized
            || hovered != st.last_hover;
        if !changed && graph_settled(st) {
            // At rest: the next frame, whenever it comes, starts afresh.
            st.last_frame = None;
            return false;
        }
        st.dirty = false;
        st.last_bounds = bounds.size();
        st.last_hover = hovered;
        st.scene.clear();

        // Step the physics while warm or grabbing; skip the O(n²) once cooled.
        if physics {
            let k = crate::graphlayout::ideal_k(n);
            crate::graphlayout::fr_step3(
                &mut st.pos,
                &mut st.vel,
                &self.layout.edges,
                pinned,
                k,
                st.alpha,
                dt * 4.0,
            );
            // Per unit of time, not per frame (a 120 Hz display used to cool
            // twice as fast as a 60 Hz one).
            st.alpha = crate::graphlayout::cool(st.alpha, dt * 4.0);
        }
        if !self.is_3d && !switching {
            // Flat 2D, the camera face-on: relax the depth toward the z=0
            // plane, where it no longer shows. (During the switch it would
            // move the picture under the camera's own move.)
            let f = 1.0 - ease_step(dt, 1.0 / 7.0);
            for p in st.pos.iter_mut() {
                p[2] *= f;
            }
            for v in st.vel.iter_mut() {
                v[2] = 0.0;
            }
        }

        // --- Framing ----------------------------------------------------------
        // The whole graph, centred. In 3D the camera turns about the graph's
        // centroid and fits a sphere round it — the same at every angle, so a
        // spin never makes the framing breathe; flat, it fits the graph's own
        // box, every bit of the frame used. Robust to a lone far-flung node.
        // Both eased toward, blended by how 3D the picture is; a new graph or
        // a resized frame takes its framing at once.
        let e = st.dim;
        let inner_w = (bounds.width - 2.0 * GRAPH_PAD).max(1.0);
        let inner_h = (bounds.height - 2.0 * GRAPH_PAD).max(1.0);
        let box_center = middle_of(&st.pos);
        // In 3D: how far out each node is drawn — across and up — at the
        // farthest it gets at any angle the camera can take: a whole turn of
        // the spin, at every tilt an orbit reaches, its perspective
        // included. Turning the camera — the spin, a drag, a fling — then
        // never zooms: the framing holds at every angle of it. It was the
        // farthest of a turn at the tilt of the moment, and a drag up or
        // down zoomed the graph in and out under the hand.
        let (mut across, mut up): (Vec<f32>, Vec<f32>) = st
            .pos
            .iter()
            .map(|p| {
                let d = [
                    p[0] - box_center[0],
                    p[1] - box_center[1],
                    p[2] - box_center[2],
                ];
                let mut far = (0.0f32, 0.0f32);
                for t in 0..TILT_SAMPLES {
                    let pitch =
                        -PITCH_LIMIT + 2.0 * PITCH_LIMIT * t as f32 / (TILT_SAMPLES - 1) as f32;
                    for k in 0..SPIN_SAMPLES {
                        let yaw = k as f32 * std::f32::consts::TAU / SPIN_SAMPLES as f32;
                        let (rx, ry, _, _) = Self::project_view(rotate(d, yaw, pitch));
                        far = (far.0.max(rx.abs()), far.1.max(ry.abs()));
                    }
                }
                far
            })
            .unzip();
        across.sort_by(f32::total_cmp);
        up.sort_by(f32::total_cmp);
        // Sampled turns can miss a node's farthest by a hair: a little room.
        let fit_3d = (inner_w / (2.0 * robust_extent(&across)))
            .min(inner_h / (2.0 * robust_extent(&up)))
            / SPIN_SAMPLE_SLACK;
        let half = |axis: usize| {
            let mut d: Vec<f32> = st
                .pos
                .iter()
                .map(|p| (p[axis] - box_center[axis]).abs())
                .collect();
            d.sort_by(f32::total_cmp);
            robust_extent(&d)
        };
        let fit_2d = (inner_w / (2.0 * half(0))).min(inner_h / (2.0 * half(1)));
        // A 3D camera at rest centres the picture as it stands: the middle
        // of what it shows, not the pivot it turns about (from some angles
        // the graph sits off to one side of it). Turning — the spin, a fling,
        // an orbit — it centres on the pivot again, the one centre no angle
        // runs out of; the two ease into each other as the camera starts and
        // stops. The scale stays the whole turn's: no zooming in and out as
        // the camera is grabbed and let go.
        //
        // A node held is not a turn of the camera: the camera holds its
        // framing while the node is held, so the node stays under the hand —
        // neither re-centred for the grab nor followed as it is pulled out —
        // and eases to the graph as it has become once it is let go. (A new
        // frame, or a switch between 3D and 2D, still frames it at once.)
        let reframe = st.fit_base <= 0.0 || resized || switching;
        // Nor is the map moved by hand in 3D: the camera, which is not
        // turning, would leave the middle of the picture for the pivot as
        // the drag began and come back as it ended, under the hand.
        let moved_3d = st.drag == Drag::Pan && self.is_3d;
        let held = (matches!(st.drag, Drag::Node(..)) || moved_3d) && !reframe;
        let still = !st.spinning && st.drag == Drag::None;
        let shift_to = if held {
            st.shift_goal
        } else if still && e > 0.0 {
            let (lo_x, hi_x, lo_y, hi_y) = st.pos.iter().fold(
                (f32::MAX, f32::MIN, f32::MAX, f32::MIN),
                |(a, b, c, d), p| {
                    let q = [
                        p[0] - box_center[0],
                        p[1] - box_center[1],
                        p[2] - box_center[2],
                    ];
                    let (rx, ry, _, persp3) =
                        Self::project_view(rotate(q, st.yaw * e, st.pitch * e));
                    let persp = 1.0 + (persp3 - 1.0) * e;
                    let (x, y) = (rx / persp3 * persp, ry / persp3 * persp);
                    (a.min(x), b.max(x), c.min(y), d.max(y))
                },
            );
            if n == 0 {
                (0.0, 0.0)
            } else {
                ((lo_x + hi_x) / 2.0, (lo_y + hi_y) / 2.0)
            }
        } else {
            (0.0, 0.0)
        };
        let (fit_to, center_to) = if held {
            (st.fit_base, st.center)
        } else {
            (fit_2d + (fit_3d - fit_2d) * e, box_center)
        };
        // The node a search found: the camera centres it — eased there as
        // any re-centring is.
        let focused = st.focus.filter(|&f| f < n && !held);
        let center_to = focused.map_or(center_to, |f| st.pos[f]);
        // In the middle of the map — or, its panel over the map's right
        // side, of what the panel leaves.
        let shift_to = if focused.is_some() {
            (st.focus_aside / (fit_to * st.zoom).max(1e-3), 0.0)
        } else {
            shift_to
        };
        // While the mode switches, the blend of the two framings moves as
        // smoothly as the switch does: followed, not eased after.
        if reframe {
            st.fit_base = fit_to;
            st.center = center_to;
            st.shift = shift_to;
            st.shift_vel = (0.0, 0.0);
            st.shift_goal = shift_to;
        } else {
            let step = ease_step(dt, FRAME_TAU);
            st.fit_base += (fit_to - st.fit_base) * step;
            for (now, to) in st.center.iter_mut().zip(center_to) {
                *now += (to - *now) * step;
            }
            // The re-centring jumps its target when the camera starts or
            // stops: the target eased in, then a critically damped spring
            // takes it there — from rest, its acceleration building.
            let lead = ease_step(dt, LEAD_TAU);
            let goal = (
                st.shift_goal.0 + (shift_to.0 - st.shift_goal.0) * lead,
                st.shift_goal.1 + (shift_to.1 - st.shift_goal.1) * lead,
            );
            st.shift_goal = goal;
            let (x, vx) = spring(st.shift.0 - goal.0, st.shift_vel.0, SHIFT_RATE, dt);
            let (y, vy) = spring(st.shift.1 - goal.1, st.shift_vel.1, SHIFT_RATE, dt);
            st.shift = (goal.0 + x, goal.1 + y);
            st.shift_vel = (vx, vy);
        }
        let near_fit = (st.fit_base / fit_to - 1.0).abs() < 1e-3;
        let near_center = (0..3).all(|c| (st.center[c] - center_to[c]).abs() < 0.05);
        let near_shift = (st.shift.0 - shift_to.0).abs() < 0.05
            && (st.shift.1 - shift_to.1).abs() < 0.05
            && st.shift_vel.0.abs() < 0.5
            && st.shift_vel.1.abs() < 0.5
            && (st.shift_goal.0 - shift_to.0).abs() < 0.05
            && (st.shift_goal.1 - shift_to.1).abs() < 0.05;
        st.framing = !(near_fit && near_center && near_shift);
        if !st.framing {
            st.fit_base = fit_to;
            st.center = center_to;
            st.shift = shift_to;
            st.shift_vel = (0.0, 0.0);
            st.shift_goal = shift_to;
        }
        st.fit_scale = st.fit_base.max(1e-4) * st.zoom;
        st.fit_off = (bounds.width * 0.5, bounds.height * 0.5);
        // --- Label opacities ------------------------------------------------
        // Compute each label's *target* opacity (depth fade × whether the
        // declutter keeps it) and side, then ease the stored ones toward
        // them — so the depth fade, the discrete declutter flips and a label
        // changing sides all resolve as cross-fades instead of pops.
        let lproj = self.project_all(bounds, st);
        let (mut minz, mut maxz) = (f32::MAX, f32::MIN);
        for p in &lproj {
            minz = minz.min(p.2);
            maxz = maxz.max(p.2);
        }
        let span = (maxz - minz).max(1.0);
        // The depth fade thins a crowd of labels; a few nodes keep all
        // their names. Measured against the nodes' own depths, it took the
        // farthest label away whatever the map, and a map of three files
        // named one of them. Full from a few dozen nodes up.
        let depth_fade = e * ((n as f32 - FADE_FREE_NODES) / FADE_FULL_NODES).clamp(0.0, 1.0);
        // Priority: hovered first, then what a search found (the node in
        // focus before the rest), then nearest the camera — and of those
        // as near, as all are on a flat map, the weightiest: the nodes the
        // map hangs from went unnamed in its crowd, placed in the order
        // the layout listed them.
        let lit = self.lit.as_ref();
        let first = |i: usize| -> u8 {
            u8::from(hovered == Some(i)) * 4
                + u8::from(lit.is_some_and(|l| l.focus == Some(i))) * 2
                + u8::from(lit.is_some_and(|l| l.found.get(i) == Some(&true)))
        };
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| {
            first(b)
                .cmp(&first(a))
                .then(lproj[b].2.total_cmp(&lproj[a].2))
                .then(
                    self.layout.nodes[b]
                        .weight
                        .total_cmp(&self.layout.nodes[a].weight),
                )
        });
        // What a label must keep clear of: the labels placed before it, and
        // every node's own disc. A label moved off a neighbour's label went
        // over that neighbour's dot ("discounts.py" ending on pricing.py's).
        // A search's hits keep clear of labels only: lit, they are named
        // over a crowd's dots, or a hit in a dense map went unnamed.
        let discs: Vec<iced::Rectangle> = lproj
            .iter()
            .zip(&self.layout.nodes)
            .map(|(&(x, y, _, persp), node)| node_disc(x, y, node_radius(node.weight, persp)))
            .collect();
        let mut placed: Vec<iced::Rectangle> = Vec::new();
        let mut target = vec![0.0f32; n];
        let mut side = st.label_side_target.clone();
        side.resize(n, 0.0);
        for &i in &order {
            let (x, y, z, persp) = lproj[i];
            // The node in focus is named as the hovered one is: whatever
            // its depth, over whatever its label would cover.
            let is_hover = hovered == Some(i) || lit.is_some_and(|l| l.focus == Some(i));
            let fade = if is_hover {
                1.0
            } else {
                1.0 - depth_fade + depth_fade * smoothstep(0.34, 0.82, (z - minz) / span)
            };
            let r = node_radius(self.layout.nodes[i].weight, persp);
            // The width the label is actually drawn at, not a per-char guess.
            let width = st.label_w.get(i).copied().unwrap_or(0.0);
            // Left of its node when it would run off the right edge — and
            // back only once there is room to spare, so a node near the edge
            // does not flick its label from side to side.
            let past = x + r + 3.0 + width - (bounds.width - 2.0);
            side[i] = if side[i] >= 0.5 {
                if past > -LABEL_SIDE_SLACK { 1.0 } else { 0.0 }
            } else if past > 0.0 {
                1.0
            } else {
                0.0
            };
            if fade <= 0.006 {
                continue; // too deep to bother placing
            }
            let left = side[i] >= 0.5;
            let spot = if is_hover {
                Some((label_rect(x, y, r, width, left), left))
            } else {
                let found = lit.is_some_and(|l| l.found.get(i) == Some(&true));
                let obstacles: &[&[iced::Rectangle]] = if found {
                    &[&placed]
                } else {
                    &[&placed, &discs]
                };
                // A map in 3D turns, and what stands in a label's way
                // comes and goes with every node that passes: given the
                // other side whenever its own was taken, a name crossed
                // its node and back again and again as the map turned. It
                // keeps its side there, and waits out what covers it.
                let across = (!self.is_3d).then_some(bounds.width);
                label_spot(obstacles, x, y, r, width, left, across)
            };
            if let Some((rect, left)) = spot {
                side[i] = if left { 1.0 } else { 0.0 };
                target[i] = fade;
                // Only a (near) fully-shown label reserves space, so a barely
                // there one can't hide a solid neighbour.
                if is_hover || fade > 0.6 {
                    placed.push(rect);
                }
            }
        }
        // A label coming in waits while one going out still shows where it
        // goes, and that one goes quickly: cross-faded over each other, the
        // two read as neither (a small map, turning). One already shown
        // stays; only the one leaving hurries.
        let alpha_of = |i: usize| st.label_alpha.get(i).copied().unwrap_or(0.0);
        let rect_of = |i: usize, left: bool| {
            let (x, y, _, persp) = lproj[i];
            let r = node_radius(self.layout.nodes[i].weight, persp);
            label_rect(x, y, r, st.label_w.get(i).copied().unwrap_or(0.0), left)
        };
        let going: Vec<(usize, iced::Rectangle)> = (0..n)
            .filter(|&j| target[j] <= 0.0 && alpha_of(j) > LABEL_GONE)
            .map(|j| {
                let left = st.label_side.get(j).copied().unwrap_or(0.0) >= 0.5;
                (j, rect_of(j, left))
            })
            .collect();
        let mut hold = vec![false; n];
        let mut hurry = vec![false; n];
        if !going.is_empty() {
            for i in (0..n).filter(|&i| target[i] > 0.0) {
                let rect = rect_of(i, side[i] >= 0.5);
                let named = hovered == Some(i) || lit.is_some_and(|l| l.focus == Some(i));
                for &(j, there) in &going {
                    if j != i && rects_overlap(rect, there) {
                        hurry[j] = true;
                        hold[i] |= !named && alpha_of(i) < LABEL_SHOWN;
                    }
                }
            }
        }
        let step = ease_step(dt, LABEL_TAU);
        let quick = ease_step(dt, LABEL_TAU / 3.0);
        for (i, (now, &to)) in st.label_alpha.iter_mut().zip(&target).enumerate() {
            // Held where it is, never back: its target stays, so the map
            // is not at rest until it has come in.
            let to = if hold[i] { now.min(to) } else { to };
            *now += (to - *now) * if hurry[i] { quick } else { step };
            if (*now - to).abs() <= LABEL_EPS {
                *now = to;
            }
        }
        for (now, to) in st.label_side.iter_mut().zip(&side) {
            *now += (to - *now) * step;
            if (*now - to).abs() <= LABEL_EPS {
                *now = *to;
            }
        }
        // A graph just opened is named as it will be, at once: its names
        // faded in, and those on the left of their nodes crossed over from
        // the right, over a map that otherwise stood still.
        if opening {
            st.label_alpha.clone_from(&target);
            st.label_side.clone_from(&side);
        }
        st.label_target = target;
        st.label_side_target = side;
        !graph_settled(st)
    }

    /// Draw the scene: edges, then nodes far → near, then labels — all but the
    /// `hovered` node and its label, which the caller draws on top.
    fn draw_scene(
        &self,
        frame: &mut iced::widget::canvas::Frame,
        st: &GraphState,
        proj: &[(f32, f32, f32, f32)],
        hovered: Option<usize>,
    ) {
        use iced::widget::canvas::{Path, Stroke};
        let (mut minz, mut maxz) = (f32::MAX, f32::MIN);
        for p in proj {
            minz = minz.min(p.2);
            maxz = maxz.max(p.2);
        }
        let span = (maxz - minz).max(1.0);
        let near = |z: f32| ((z - minz) / span).clamp(0.0, 1.0); // 0 far … 1 near
        let radius = |i: usize| node_radius(self.layout.nodes[i].weight, proj[i].3);

        // Directed edges: a thin line plus a small arrowhead at the file being
        // imported (an arrow arriving at a node = it is imported; leaving = it
        // imports). Faded with depth like the rest of the scene.
        for &(a, b) in &self.layout.edges {
            let (Some(&(ax, ay, az, _)), Some(&(bx, by, bz, _))) = (proj.get(a), proj.get(b))
            else {
                continue;
            };
            let d = 1.0 - st.dim + st.dim * (near(az) + near(bz)) * 0.5;
            // A search on: the links of the node in focus lit, links between
            // what it lit as they are, the rest stepped back.
            let (d, toward) = match &self.lit {
                Some(lit) if lit.focus == Some(a) || lit.focus == Some(b) => (1.0, true),
                Some(lit) if lit.lit(a) && lit.lit(b) => (d, false),
                Some(_) => (d * DIMMED, false),
                None => (d, false),
            };
            let (dx, dy) = (bx - ax, by - ay);
            let len = (dx * dx + dy * dy).sqrt();
            if len < 2.0 {
                continue;
            }
            let (ux, uy) = (dx / len, dy / len);
            let (nx, ny) = (-uy, ux); // perpendicular
            // From just off the importer to the imported node's near edge —
            // off its ring, where it has one: a line ran through the ring
            // to the disc, and the arrowhead stood inside it.
            let (from, to) = (
                radius(a) + self.ring_reach(a) + 1.0,
                radius(b) + self.ring_reach(b) + 1.0,
            );
            if len <= from + to {
                continue;
            }
            let (sx, sy) = (ax + ux * from, ay + uy * from);
            let (tx, ty) = (bx - ux * to, by - uy * to);
            let (edge, width) = if toward {
                (theme::with_alpha(theme::accent(), 0.75), 1.4)
            } else {
                (
                    theme::with_alpha(theme::graph_edge(), 0.16 + 0.34 * d),
                    0.6 + d * 0.4,
                )
            };
            frame.stroke(
                &Path::line(iced::Point::new(sx, sy), iced::Point::new(tx, ty)),
                Stroke::default().with_width(width).with_color(edge),
            );
            // Small arrowhead at the imported end.
            let ah = 3.8; // length
            let aw = 1.6; // half-width
            let (cx, cy) = (tx - ux * ah, ty - uy * ah);
            let head = Path::new(|p| {
                p.move_to(iced::Point::new(tx, ty));
                p.line_to(iced::Point::new(cx + nx * aw, cy + ny * aw));
                p.line_to(iced::Point::new(cx - nx * aw, cy - ny * aw));
                p.close();
            });
            frame.fill(
                &head,
                theme::with_alpha(theme::graph_arrow(), 0.26 + 0.44 * d),
            );
        }

        // Nodes drawn far → near so nearer ones occlude; sized by perspective,
        // coloured by language + hierarchy depth. A file in an import cycle keeps
        // its hue and gains a gold ring.
        let mut order: Vec<usize> = (0..proj.len()).collect();
        order.sort_by(|&a, &b| proj[a].2.total_cmp(&proj[b].2));
        for &i in order.iter().filter(|&&i| Some(i) != hovered) {
            self.draw_node(frame, i, proj[i], radius(i), false);
        }

        // Labels: just draw each at its eased opacity (`tick` already did the
        // depth fade + declutter into `label_alpha`), so they cross-fade in and
        // out smoothly as the graph rotates instead of popping.
        for (i, &p) in proj.iter().enumerate() {
            if Some(i) == hovered {
                continue;
            }
            let la = st.label_alpha.get(i).copied().unwrap_or(0.0);
            let la = match &self.lit {
                Some(lit) if !lit.lit(i) => la * DIMMED,
                _ => la,
            };
            if la >= 0.01 {
                let side = st.label_side.get(i).copied().unwrap_or(0.0);
                self.draw_label(frame, i, p, radius(i), la, side, false);
            } else {
                self.keep_label(frame, i, p);
            }
        }
    }

    /// One node disc (and its cycle ring), in the hover color when `hover`.
    fn draw_node(
        &self,
        frame: &mut iced::widget::canvas::Frame,
        i: usize,
        (x, y, _, _): (f32, f32, f32, f32),
        r: f32,
        hover: bool,
    ) {
        use iced::widget::canvas::{Path, Stroke};
        let nd = &self.layout.nodes[i];
        // Hue = language, paleness = hierarchy depth (stable across rotation).
        let color = if hover {
            theme::fg()
        } else if let Some(churn) = self.heat {
            heat_color(churn.heat_of(&nd.file))
        } else {
            hier_shade(
                lang_dot_color(clew_core::imports::language_of(&nd.file)),
                nd.depth,
            )
        };
        // A search on: what it did not find steps back.
        let lit = self.lit.as_ref();
        let color = match lit {
            Some(lit) if !hover && !lit.lit(i) => theme::with_alpha(color, DIMMED),
            _ => color,
        };
        frame.fill(&Path::circle(iced::Point::new(x, y), r), color);
        // What it found is ringed in the accent; the one the camera is on,
        // more strongly.
        if let Some((pad, width)) = self.lit_ring(i) {
            frame.stroke(
                &Path::circle(iced::Point::new(x, y), r + pad),
                Stroke::default()
                    .with_width(width)
                    .with_color(theme::accent()),
            );
        }
        if self.is_visited(i) {
            // The last run stopped here: a ring in the live colour.
            let (pad, width) = VISITED_RING;
            frame.stroke(
                &Path::circle(iced::Point::new(x, y), r + pad),
                Stroke::default()
                    .with_width(width)
                    .with_color(theme::with_alpha(theme::success(), 0.9)),
            );
        }
        if nd.cyclic {
            let (pad, width) = CYCLE_RING;
            frame.stroke(
                &Path::circle(iced::Point::new(x, y), r + pad),
                Stroke::default()
                    .with_width(width)
                    .with_color(theme::with_alpha(theme::warning(), 0.75)),
            );
        }
    }

    /// Whether the last debug run stopped in node `i`'s file (`visited`).
    fn is_visited(&self, i: usize) -> bool {
        self.visited
            .as_ref()
            .is_some_and(|v| v.contains(&self.layout.nodes[i].file))
    }

    /// The ring a search draws round node `i`, as [`FOCUS_RING`] is given:
    /// the one the camera is on, or one it found.
    fn lit_ring(&self, i: usize) -> Option<(f32, f32)> {
        let lit = self.lit.as_ref()?;
        if lit.focus == Some(i) {
            Some(FOCUS_RING)
        } else if lit.found.get(i) == Some(&true) {
            Some(FOUND_RING)
        } else {
            None
        }
    }

    /// How far past its disc node `i` is drawn: to the outer edge of its
    /// outermost ring, or nothing. An edge stops short of it.
    fn ring_reach(&self, i: usize) -> f32 {
        let outer = |(pad, width): (f32, f32)| pad + width / 2.0;
        let mut reach = self.lit_ring(i).map_or(0.0, outer);
        if self.is_visited(i) {
            reach = reach.max(outer(VISITED_RING));
        }
        if self.layout.nodes[i].cyclic {
            reach = reach.max(outer(CYCLE_RING));
        }
        reach
    }

    /// Keep a faded-out label's texture on the GPU: drawn invisibly, at a
    /// point, so it stays in the renderer's image atlas. One a frame does
    /// not draw is dropped from it as soon as any other image is added,
    /// and every label fading back in as the map turned was uploaded
    /// again, evicting others — work on every frame of a spin.
    fn keep_label(
        &self,
        frame: &mut iced::widget::canvas::Frame,
        i: usize,
        (x, y, _, _): (f32, f32, f32, f32),
    ) {
        let nd = &self.layout.nodes[i];
        if let Some(tex) = super::graph_labels::label_texture(&nd.label, theme::fg_muted()) {
            frame.draw_image(
                iced::Rectangle::new(iced::Point::new(x, y), iced::Size::new(1.0, 1.0)),
                iced::advanced::image::Image::new(tex.handle).opacity(0.0),
            );
        }
    }

    /// One node label at opacity `alpha`, on the node's right or — `side`
    /// 1 — its left; between, as a label changing sides is drawn
    /// ([`label_on_side`]).
    #[allow(clippy::too_many_arguments)]
    fn draw_label(
        &self,
        frame: &mut iced::widget::canvas::Frame,
        i: usize,
        (x, y, _, _): (f32, f32, f32, f32),
        r: f32,
        alpha: f32,
        side: f32,
        hover: bool,
    ) {
        let (left, share) = label_side_drawn(side, hover);
        let a = alpha.min(1.0) * share;
        if a >= 0.01 {
            self.draw_label_at(frame, i, (x, y), r, a, left, hover);
        }
    }

    /// One node label at opacity `alpha`, right of its node or `left` of it.
    #[allow(clippy::too_many_arguments)]
    fn draw_label_at(
        &self,
        frame: &mut iced::widget::canvas::Frame,
        i: usize,
        (x, y): (f32, f32),
        r: f32,
        alpha: f32,
        left: bool,
        hover: bool,
    ) {
        use iced::widget::canvas::Text;
        let nd = &self.layout.nodes[i];
        let color = if hover {
            theme::fg()
        } else {
            theme::fg_muted()
        };
        // Draw the label as a cached texture so it glides sub-pixel as the
        // map spins (canvas text snaps to the pixel grid → visible shake);
        // fall back to `fill_text` for labels the texture font cannot draw.
        match super::graph_labels::label_texture(&nd.label, color) {
            Some(tex) => {
                let bx = if left {
                    x - r - 3.0 - tex.width
                } else {
                    x + r + 3.0
                };
                frame.draw_image(
                    iced::Rectangle::new(
                        iced::Point::new(bx, y - tex.height / 2.0),
                        iced::Size::new(tex.width, tex.height),
                    ),
                    iced::advanced::image::Image::new(tex.handle)
                        .filter_method(iced::advanced::image::FilterMethod::Linear)
                        .opacity(alpha),
                );
            }
            None => {
                let (text_x, align_x) = if left {
                    (x - r - 3.0, iced::alignment::Horizontal::Right)
                } else {
                    (x + r + 3.0, iced::alignment::Horizontal::Left)
                };
                frame.fill_text(Text {
                    content: nd.label.clone(),
                    position: iced::Point::new(text_x, y),
                    color: theme::with_alpha(color, alpha),
                    size: super::graph_labels::SIZE.into(),
                    align_x: align_x.into(),
                    align_y: iced::alignment::Vertical::Center,
                    ..Text::default()
                });
            }
        }
    }
}

/// Which side of its node a label changing sides (`side`, 0 right … 1
/// left) is drawn on, and how much of it: out on the one, then in on the
/// other. Cross-faded, it showed on both sides of its node at once —
/// "pricing.py" twice, one dim, one bright, over a neighbour's.
fn label_on_side(side: f32) -> (bool, f32) {
    let side = side.clamp(0.0, 1.0);
    if side < 0.5 {
        (false, 1.0 - 2.0 * side)
    } else {
        (true, 2.0 * side - 1.0)
    }
}

/// [`label_on_side`], but the label of the node under the pointer is
/// whole on the side it is going to: faded through nothing, the name of
/// the node pointed at was gone for frames.
fn label_side_drawn(side: f32, hover: bool) -> (bool, f32) {
    if hover {
        (side >= 0.5, 1.0)
    } else {
        label_on_side(side)
    }
}

/// Where a label goes beside its node at `(x, y)` of radius `r`: right of
/// it, or `left`.
fn label_rect(x: f32, y: f32, r: f32, width: f32, left: bool) -> iced::Rectangle {
    iced::Rectangle {
        x: if left {
            x - r - 3.0 - width
        } else {
            x + r + 3.0
        },
        y: y - 6.5,
        width,
        height: 13.0,
    }
}

/// The room a node's disc of radius `r` at `(x, y)` takes from labels: the
/// disc, and a pixel round it.
fn node_disc(x: f32, y: f32, r: f32) -> iced::Rectangle {
    let r = r + 1.0;
    iced::Rectangle {
        x: x - r,
        y: y - r,
        width: 2.0 * r,
        height: 2.0 * r,
    }
}

/// A free place for a node's label among those `placed`: on its side
/// (`left` or right), else — on a map `across` wide that lets it cross —
/// on the other where that is free and inside the frame: a label its
/// neighbour's took the place of was hidden, and left a node unnamed with
/// room to spare across it. `None`: no room.
fn label_spot(
    placed: &[&[iced::Rectangle]],
    x: f32,
    y: f32,
    r: f32,
    width: f32,
    left: bool,
    across: Option<f32>,
) -> Option<(iced::Rectangle, bool)> {
    let free = |rect: iced::Rectangle| {
        !placed
            .iter()
            .flat_map(|rects| rects.iter())
            .any(|p| rects_overlap(*p, rect))
    };
    let own = label_rect(x, y, r, width, left);
    if free(own) {
        return Some((own, left));
    }
    let frame_w = across?;
    let other = label_rect(x, y, r, width, !left);
    let inside = other.x >= 2.0 && other.x + other.width <= frame_w - 2.0;
    (inside && free(other)).then_some((other, !left))
}

/// Axis-aligned overlap test for label decluttering.
pub(crate) fn rects_overlap(a: iced::Rectangle, b: iced::Rectangle) -> bool {
    a.x < b.x + b.width && a.x + a.width > b.x && a.y < b.y + b.height && a.y + a.height > b.y
}

impl iced::widget::canvas::Program<Message> for GraphCanvas<'_> {
    type State = GraphState;

    fn draw(
        &self,
        state: &GraphState,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::Frame;
        let proj = self.project_all(bounds, state);
        // The node under the pointer — else the one picked, lit as long as
        // it is: clicked, nothing on the map said which.
        let picked = self.picked(state);
        let hovered = cursor
            .position_in(bounds)
            .and_then(|c| self.hit(c, bounds, state))
            .or(state.hold)
            .or(picked);
        // The scene is cached: a settled map redraws (another widget animating,
        // the cursor moving elsewhere) without re-tessellating a single edge.
        // `tick` and every interaction clear it; so does a change of the hovered
        // node, of the theme or of the layout's content, which it is drawn for.
        let key = (
            hovered,
            theme::revision(),
            self.rev,
            self.paint_rev,
            self.visited_rev,
            self.lit.as_ref().map_or(0, |lit| lit.key),
        );
        if state.scene_key.get() != Some(key) {
            state.scene.clear();
            state.scene_key.set(Some(key));
        }
        let scene = state.scene.draw(renderer, bounds.size(), |frame| {
            self.draw_scene(frame, state, &proj, hovered);
        });
        // Jump mode's codes: each node whose name shows — a code on a dot
        // with no name says nothing of what it picks — as a click picks
        // it.
        if super::jump::spotting() {
            for (i, &(x, y, _, persp)) in proj.iter().enumerate() {
                if state.label_alpha.get(i).copied().unwrap_or(0.0) < 0.5 {
                    continue;
                }
                let r = node_radius(self.layout.nodes[i].weight, persp);
                let disc = iced::Rectangle {
                    x: bounds.x + x - r,
                    y: bounds.y + y - r,
                    width: 2.0 * r,
                    height: 2.0 * r,
                };
                if bounds.contains(disc.center())
                    && let Some(message) = self.pick_message(i)
                {
                    super::jump::spot(disc, bounds, message);
                }
            }
        }
        // The hovered node and its label, on top.
        let mut top = Frame::new(renderer, bounds.size());
        if let Some(i) = hovered.filter(|&i| i < proj.len()) {
            let r = node_radius(self.layout.nodes[i].weight, proj[i].3);
            self.draw_node(&mut top, i, proj[i], r, true);
            let la = state.label_alpha.get(i).copied().unwrap_or(1.0);
            let side = state.label_side.get(i).copied().unwrap_or(0.0);
            self.draw_label(&mut top, i, proj[i], r, la.max(0.01), side, true);
        }
        vec![scene, top.into_geometry()]
    }

    fn update(
        &self,
        state: &mut GraphState,
        event: &iced::Event,
        bounds: iced::Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> Option<iced::widget::canvas::Action<Message>> {
        use iced::mouse;
        use iced::widget::canvas::Action;
        // The camera put back where it starts, asked from the header.
        if state.fit_rev != self.fit_rev {
            state.fit_rev = self.fit_rev;
            state.focus = None;
            state.zoom_target = 1.0;
            state.zoom_at = None;
            state.zoom_vel = 0.0;
            state.unmove();
            state.yaw = 0.6;
            state.pitch = 0.35;
            state.yaw_vel = 0.0;
            state.pitch_vel = 0.0;
            state.touch();
            if !matches!(
                event,
                iced::Event::Window(iced::window::Event::RedrawRequested(_))
            ) {
                return Some(Action::request_redraw());
            }
        }
        // The search sent the camera to a node — zoomed in on it, centred
        // (`tick`), the spin held — or, cleared, back over the whole map.
        let lit_key = self.lit.as_ref().map_or(0, |lit| lit.key);
        if state.focus_rev != self.focus_rev || state.lit_key != lit_key {
            if state.focus_rev != self.focus_rev {
                state.focus_rev = self.focus_rev;
                let (focus, searched) = self.camera_on();
                self.go_to(state, focus, searched, self.beside());
            }
            state.lit_key = lit_key;
            state.touch();
            if !matches!(
                event,
                iced::Event::Window(iced::window::Event::RedrawRequested(_))
            ) {
                return Some(Action::request_redraw());
            }
        }
        match event {
            // Alt held makes a drag move the map (`ButtonPressed`).
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(mods)) => {
                state.mods = *mods;
                None
            }
            // Drive the live simulation: one step per frame while anything
            // moves, requesting the next frame only then — a settled map stops
            // asking.
            iced::Event::Window(iced::window::Event::RedrawRequested(now)) => self
                .tick(state, bounds, *now, cursor)
                .then(Action::request_redraw),
            // A hover change re-ranks the labels (the hovered one always
            // shows), so let the next frame recompute.
            // A node holding the spin is let go once the pointer leaves it:
            // the next frame decides.
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) if state.drag == Drag::None => {
                let hovered = cursor
                    .position_in(bounds)
                    .and_then(|c| self.hit(c, bounds, state));
                (hovered != state.last_hover || state.hold.is_some()).then(Action::request_redraw)
            }
            iced::Event::Mouse(mouse::Event::CursorLeft) if state.hold.is_some() => {
                Some(Action::request_redraw())
            }
            // Zoom (dolly) — only where enabled; the embedded Overview map lets
            // the wheel fall through to the page.
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) if self.scroll_zooms => {
                cursor.position_in(bounds)?;
                let at = cursor.position_in(bounds)?;
                let dy = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / 40.0,
                };
                // Eased to by the ticks; flat, the point under the pointer
                // stays where it is.
                state.zoom_target = (state.zoom_target * (1.0 + dy * 0.12)).clamp(0.3, 5.0);
                state.zoom_at = Some(iced::Vector::new(
                    at.x - bounds.width * 0.5,
                    at.y - bounds.height * 0.5,
                ));
                state.touch();
                Some(Action::request_redraw().and_capture())
            }
            // Press: grab a node if one is under the cursor, else orbit the view.
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.position_in(bounds).is_some() =>
            {
                let cin = cursor.position_in(bounds)?;
                state.moved = 0.0;
                state.last_cursor = cursor.position().unwrap_or(cin);
                // A grab holds the camera: no fling or spin under the hand.
                state.yaw_vel = 0.0;
                state.pitch_vel = 0.0;
                state.spin_goal = 0.0;
                state.last_yaw = state.yaw;
                state.last_pitch = state.pitch;
                // A press on a node heats nothing: a click to pick it set
                // the map moving under the pointer. A drag does, as it
                // moves (`CursorMoved`).
                // With Alt held the drag moves the map, wherever it begins:
                // in 3D a plain drag turns the camera, and a map of many
                // nodes has little empty space to begin one on.
                state.drag = match self.hit(cin, bounds, state) {
                    _ if state.mods.alt() => Drag::Pan,
                    Some(i) => Drag::Node(i, state.sig),
                    None if self.is_3d => Drag::Orbit,
                    None => Drag::Pan,
                };
                state.touch();
                Some(Action::request_redraw().and_capture())
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let abs = cursor.position().unwrap_or(state.last_cursor);
                let (dx, dy) = (abs.x - state.last_cursor.x, abs.y - state.last_cursor.y);
                let pressed = state.moved < CLICK_SLOP;
                state.moved += (dx * dx + dy * dy).sqrt();
                state.last_cursor = abs;
                match state.drag {
                    Drag::Orbit => {
                        // A turn by hand, as the press becomes one: the
                        // map's own, about its middle (`let_go`). What it
                        // is about is settled there, for the whole of it.
                        if pressed && state.moved >= CLICK_SLOP {
                            self.let_go(state, bounds);
                        }
                        state.yaw += dx * 0.008;
                        state.pitch = (state.pitch + dy * 0.008).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                    }
                    Drag::Pan if self.is_3d => {
                        state.pan_3d = iced::Vector::new(state.pan_3d.x + dx, state.pan_3d.y + dy);
                    }
                    Drag::Pan => {
                        state.pan = iced::Vector::new(state.pan.x + dx, state.pan.y + dy);
                    }
                    Drag::Node(i, sig) => {
                        if let Some(cin) = cursor.position_in(bounds)
                            && sig == state.sig
                            && i < state.pos.len()
                        {
                            state.pos[i] = self.drag_node_to(i, cin, state);
                            state.vel[i] = [0.0; 3];
                            state.alpha = state.alpha.max(0.4);
                        }
                    }
                    Drag::None => {}
                }
                state.touch();
                Some(Action::request_redraw().and_capture())
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.drag != Drag::None =>
            {
                let was = state.drag;
                state.drag = Drag::None;
                state.touch();
                // A grab that barely moved is a click — on a node still part of
                // the layout on screen: the first picks it (what it is, over
                // the map), a second opens it.
                if let Drag::Node(i, sig) = was
                    && state.moved < CLICK_SLOP
                    && sig == state.sig
                    && sig == layout_sig(self.layout)
                {
                    let msg = if self.picked(state) == Some(i) {
                        self.open_message(i)
                    } else {
                        let pick = self.pick_message(i);
                        // Picked only once the app is told.
                        if pick.is_some() {
                            state.picked = Some((i, sig));
                            // The map stays where it is — but for a node
                            // its panel is about to stand over, which is
                            // brought out from under it.
                            if self.covered(state, bounds, i) {
                                self.go_to(state, Some(i), false, true);
                            }
                        }
                        pick
                    };
                    if let Some(msg) = msg {
                        return Some(Action::publish(msg).and_capture());
                    }
                }
                // A click off the nodes puts the picked one down.
                if !matches!(was, Drag::Node(..))
                    && state.moved < CLICK_SLOP
                    && self.picked(state).is_some()
                {
                    state.picked = None;
                    return Some(
                        Action::publish(Message::Graph(GraphMsg::Picked(None))).and_capture(),
                    );
                }
                // A moved node re-settles its neighbourhood. The camera
                // turned or the map moved, the graph is as it was: heated
                // all the same, it stirred under the hand that let it go.
                if matches!(was, Drag::Node(..)) {
                    state.alpha = state.alpha.max(0.2);
                }
                Some(Action::request_redraw().and_capture())
            }
            _ => None,
        }
    }

    fn mouse_interaction(
        &self,
        state: &GraphState,
        bounds: iced::Rectangle,
        cursor: iced::advanced::mouse::Cursor,
    ) -> iced::advanced::mouse::Interaction {
        use iced::advanced::mouse::Interaction;
        if state.drag != Drag::None {
            return Interaction::Grabbing;
        }
        // A grab cursor over the map advertises that the view orbits and nodes
        // can be dragged (a plain click still opens a node).
        if cursor.is_over(bounds) {
            Interaction::Grab
        } else {
            Interaction::default()
        }
    }
}

/// Which macOS-style window control an icon draws.
#[derive(Clone, Copy)]
pub(crate) enum TrafficIcon {
    Close,
    Minimize,
    /// `true` while the window is fullscreen (draws the collapse variant).
    Fullscreen(bool),
}

/// Draws the traffic-light glyphs by hand so they match the native macOS
/// weight: thin round-capped strokes for the ✕ and −, and two solid triangles
/// with a diagonal gap for the fullscreen control. Font glyphs (Nerd Font)
/// render far too bold/large at this size, so we stroke/fill directly.
pub(crate) struct TrafficGlyph {
    pub(crate) icon: TrafficIcon,
    pub(crate) color: iced::Color,
}

impl iced::widget::canvas::Program<Message> for TrafficGlyph {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, LineCap, Path, Stroke};
        let mut frame = Frame::new(renderer, bounds.size());
        let m = bounds.width.min(bounds.height);
        let p = |x: f32, y: f32| iced::Point::new(x, y);
        // A fresh thin, round-capped stroke (Stroke isn't cheaply reusable).
        let pen = || {
            Stroke::default()
                .with_width(1.15)
                .with_color(self.color)
                .with_line_cap(LineCap::Round)
        };
        match self.icon {
            TrafficIcon::Close => {
                let a = m * 0.30;
                let b = m - a;
                frame.stroke(&Path::line(p(a, a), p(b, b)), pen());
                frame.stroke(&Path::line(p(b, a), p(a, b)), pen());
            }
            TrafficIcon::Minimize => {
                let a = m * 0.27;
                frame.stroke(&Path::line(p(a, m / 2.0), p(m - a, m / 2.0)), pen());
            }
            TrafficIcon::Fullscreen(fs) => {
                let tri = |v: [(f32, f32); 3]| {
                    Path::new(|b| {
                        b.move_to(p(v[0].0, v[0].1));
                        b.line_to(p(v[1].0, v[1].1));
                        b.line_to(p(v[2].0, v[2].1));
                        b.close();
                    })
                };
                // Small, delicate triangles with a clear diagonal gap, so the
                // fullscreen control carries the same light weight as the thin
                // ✕ and − rather than reading as a solid green disc.
                let pad = m * 0.27;
                let leg = m * 0.33;
                if fs {
                    // Collapse: two triangles meeting near the center.
                    let c = m / 2.0;
                    frame.fill(&tri([(pad, c), (c, pad), (c, c)]), self.color);
                    frame.fill(&tri([(m - pad, c), (c, m - pad), (c, c)]), self.color);
                } else {
                    // Expand: solid triangles in the top-left / bottom-right corners.
                    frame.fill(
                        &tri([(pad, pad), (pad + leg, pad), (pad, pad + leg)]),
                        self.color,
                    );
                    frame.fill(
                        &tri([
                            (m - pad, m - pad),
                            (m - pad - leg, m - pad),
                            (m - pad, m - pad - leg),
                        ]),
                        self.color,
                    );
                }
            }
        }
        vec![frame.into_geometry()]
    }
}

/// Room in a row of a graph's list: its text [`SECTION_INSET`] in, as
/// `section_header`'s title above it is, so the two line up.
const LIST_ROW_PAD: Padding = Padding {
    top: 2.0,
    right: SECTION_INSET,
    bottom: 2.0,
    left: SECTION_INSET,
};

/// A file row in the import overlay: name + directory, and `trailing` at
/// its end — the count its section ranks it by, in words ("imported by
/// 3"). Both counts stood there as arrows ("←3 →5"), in either section:
/// which way an arrow pointed was the reader's to guess.
/// A file at the project's root has no directory to name: none is shown
/// (it said ".", which reads as a stray mark).
pub(crate) fn import_file_row<'a>(
    app: &'a App,
    file: &RankedFile,
    trailing: String,
) -> Element<'a, Message> {
    import_path_row(app, &file.path, trailing)
}

/// [`import_file_row`], of the file at `path`.
fn import_path_row<'a>(
    app: &'a App,
    path: &std::path::Path,
    trailing: String,
) -> Element<'a, Message> {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let said = path.display().to_string();
    button(
        row![
            text(name.to_string())
                .size(ts::BODY)
                .wrapping(Wrapping::None),
            space().width(6),
            text(folder_of(app, path))
                .size(ts::CAPTION)
                .color(theme::dim())
                .wrapping(Wrapping::None),
            space().width(Fill),
            text(trailing)
                .size(ts::CAPTION)
                .color(theme::dim())
                .wrapping(Wrapping::None),
        ]
        .align_y(iced::Center),
    )
    .style(theme::list_row(false))
    .width(Fill)
    // Left padding matches `section_header`'s so the file name lines up with
    // the section title above it.
    .padding(LIST_ROW_PAD)
    .on_press(super::heard::row(
        move || said,
        Message::Graph(GraphMsg::OverlayOpenImports(path.to_path_buf())),
    ))
    .into()
}

/// An external package's row in the import overlay: its name, and at its
/// end how many files import it, in the words a file's row says that in.
/// No row to press: it is in no file of the project.
fn package_row<'a>(name: &str, files: usize) -> Element<'a, Message> {
    container(
        row![
            text(name.to_string())
                .size(ts::BODY)
                .wrapping(Wrapping::None),
            space().width(Fill),
            text(tr!("imported by {n}", n = files).to_string())
                .size(ts::CAPTION)
                .color(theme::dim())
                .wrapping(Wrapping::None),
        ]
        .align_y(iced::Center),
    )
    .width(Fill)
    .padding(LIST_ROW_PAD)
    .into()
}

/// What a list leaves out of what it has rows for, under them.
fn more_row<'a>(left_out: usize) -> Element<'a, Message> {
    container(
        text(tr!("… and {n} more", n = left_out).to_string())
            .size(ts::CAPTION)
            .color(theme::dim()),
    )
    .padding([2.0, SECTION_INSET])
    .into()
}

/// The most files one import cycle's rows name, and the room between two
/// cycles' rows.
const CYCLE_ROWS_MOST: usize = 12;
const CYCLE_GAP: f32 = 6.0;
/// The most external packages the list has rows for.
const PACKAGE_ROWS_MOST: usize = 200;

pub(crate) fn project_imports_body(app: &App) -> Element<'_, Message> {
    if let Some(nothing) = nothing_in(app, crate::Overlay::ProjectImports) {
        return nothing.view();
    }

    // Something typed in its search: the files and packages it finds, in
    // place of the rankings — which name a dozen files each.
    if !app.graph_search.trim().is_empty() {
        return imports_found_body(app);
    }

    // Counting, collecting and ranking walk the whole graph: done by the
    // import job, off this thread, when the graph's structure changed —
    // of the project, and of each language's part of it.
    let ranks = app.import_ranks_shown();
    let cycles = app.import_cycles_shown();

    // How many of each, the chips beside the title say (`listed`).
    let mut rows: Vec<Element<'_, Message>> = Vec::new();

    // Cycles — a real structural smell worth surfacing first. Each a
    // group of rows, a file a row as any of the list is: its name, its
    // folder — two `mod.rs` of a cycle are told apart by it — and opened
    // by a press. A cycle was a line of bare names joined by arrows, in
    // the warning's colour and not to be pressed; and files that import
    // one another are in no order a line of arrows can honestly draw
    // (a cycle is a strongly connected part of the graph). Their mark
    // the map's ring, once, by the heading.
    if !cycles.is_empty() {
        rows.push(super::explain_view::section_header_marked(
            tr!("Import Cycles"),
            Some(cycle_mark()),
        ));
        for (k, cycle) in cycles.iter().enumerate() {
            if k > 0 {
                rows.push(space().height(CYCLE_GAP).into());
            }
            rows.extend(
                cycle
                    .iter()
                    .take(CYCLE_ROWS_MOST)
                    .map(|file| import_path_row(app, file, String::new())),
            );
            if cycle.len() > CYCLE_ROWS_MOST {
                rows.push(more_row(cycle.len() - CYCLE_ROWS_MOST));
            }
        }
    }

    // The files the most others import — the architectural hubs.
    rows.push(section_header(tr!("Most Imported")));
    for file in &ranks.by_fan_in {
        rows.push(import_file_row(
            app,
            file,
            tr!("imported by {n}", n = file.fan_in).to_string(),
        ));
    }

    // The files that import the most others.
    rows.push(section_header(tr!("Imports the Most")));
    for file in &ranks.by_fan_out {
        rows.push(import_file_row(
            app,
            file,
            tr!("imports {n}", n = file.fan_out).to_string(),
        ));
    }

    rows.extend(churn_rows(app));

    // External packages the project pulls in, the most imported first:
    // a row each. They were one paragraph of names by the alphabet, a
    // package one file imports beside one every file does.
    if !ranks.externals.is_empty() {
        rows.push(section_header(tr!("External Packages")));
        rows.extend(
            ranks
                .externals
                .iter()
                .take(PACKAGE_ROWS_MOST)
                .map(|(name, files)| package_row(name, *files)),
        );
        if ranks.externals.len() > PACKAGE_ROWS_MOST {
            rows.push(more_row(ranks.externals.len() - PACKAGE_ROWS_MOST));
        }
    }

    scrollable(Column::with_children(rows).spacing(3).width(Fill))
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(iced::Length::Fill)
        .into()
}

/// The most rows the Import Graph's list shows of the files its search
/// finds.
const IMPORTS_FOUND_MOST: usize = 200;

/// The Import Graph's list while its search holds a query: every file of
/// the graph it finds — on the map or not — each with how many import it,
/// and opened as any row of the list is; then the external packages it
/// finds.
fn imports_found_body(app: &App) -> Element<'_, Message> {
    let ranks = app.import_ranks_shown();
    let found = imports_found(app);
    if found.files.is_empty() && found.packages.is_empty() {
        return Nothing::found().view();
    }
    let mut rows: Vec<Element<'_, Message>> = found
        .files
        .iter()
        .take(IMPORTS_FOUND_MOST)
        .filter_map(|&at| ranks.all.get(at))
        .map(|file| {
            import_file_row(
                app,
                file,
                tr!("imported by {n}", n = file.fan_in).to_string(),
            )
        })
        .collect();
    if found.files.len() > IMPORTS_FOUND_MOST {
        rows.push(more_row(found.files.len() - IMPORTS_FOUND_MOST));
    }
    if !found.packages.is_empty() {
        rows.push(section_header(tr!("External Packages")));
        rows.extend(
            found
                .packages
                .iter()
                .take(PACKAGE_ROWS_MOST)
                .filter_map(|&at| ranks.externals.get(at))
                .map(|(name, files)| package_row(name, *files)),
        );
    }
    scrollable(Column::with_children(rows).spacing(3).width(Fill))
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(iced::Length::Fill)
        .into()
}

/// What the Import Graph's search finds, best first, as the map's search
/// ranks its nodes ([`graph_matches`]): a file whose name is the query —
/// with its extension or without — then one whose name starts with it,
/// then one whose name holds it, then one a folder over it does, case
/// aside; among each, the file with the most imports to and from it
/// first. An external package by its name likewise, the most imported
/// first.
pub(crate) fn imports_found(app: &App) -> std::sync::Arc<ImportsFound> {
    let query = app.graph_search.trim().to_lowercase();
    // Among the files of the languages the graph is narrowed to: places
    // in the rankings shown.
    app.proj.view_memo.imports_found.get_or(
        (
            app.proj.import_graph_rev,
            app.import_ranks_id(),
            query.clone(),
        ),
        || {
            if query.is_empty() {
                return ImportsFound::default();
            }
            let ranks = app.import_ranks_shown();
            let rank = |name: &str| {
                if name == query {
                    Some(0)
                } else if name.starts_with(&query) {
                    Some(1)
                } else if name.contains(&query) {
                    Some(2)
                } else {
                    None
                }
            };
            let mut files: Vec<(u8, usize)> = ranks
                .all
                .iter()
                .enumerate()
                .filter_map(|(at, file)| {
                    let part = |part: Option<&std::ffi::OsStr>| {
                        part.map(|s| s.to_string_lossy().to_lowercase())
                            .unwrap_or_default()
                    };
                    let (name, stem) = (part(file.path.file_name()), part(file.path.file_stem()));
                    let found = rank(&name)
                        .map(|found| if stem == query { 0 } else { found })
                        .or_else(|| {
                            rel_of(app, &file.path)
                                .to_lowercase()
                                .contains(&query)
                                .then_some(3)
                        })?;
                    Some((found, at))
                })
                .collect();
            files.sort_by(|&(ra, a), &(rb, b)| {
                let (fa, fb) = (&ranks.all[a], &ranks.all[b]);
                ra.cmp(&rb)
                    .then((fb.fan_in + fb.fan_out).cmp(&(fa.fan_in + fa.fan_out)))
                    .then_with(|| fa.path.cmp(&fb.path))
            });
            let mut packages: Vec<(u8, usize)> = ranks
                .externals
                .iter()
                .enumerate()
                .filter_map(|(at, (name, _))| Some((rank(&name.to_lowercase())?, at)))
                .collect();
            // By place within a rank: the packages are held the most
            // imported first.
            packages.sort();
            ImportsFound {
                files: files.into_iter().map(|(_, at)| at).collect(),
                packages: packages.into_iter().map(|(_, at)| at).collect(),
            }
        },
    )
}

/// The languages the map of `g` draws files of, the one with the most
/// first: what the Import Graph's filter lists. Found by the import job,
/// with the rankings, off the window's thread.
pub(crate) fn import_languages(g: &crate::imports::ImportGraph) -> Vec<&'static str> {
    use crate::app::{import_graph_language, language_shown, languages_by_count};
    let mut count = std::collections::HashMap::new();
    for file in g.files() {
        if import_graph_language(&file)
            && let Some(lang) = language_shown(&file)
        {
            *count.entry(lang).or_default() += 1;
        }
    }
    languages_by_count(count)
}

/// The import overlay's numbers for graph `g`: its file and edge counts,
/// its external packages by how many files import each, every file's
/// fan-in and fan-out, and the top 12 files by each (ties by path). Each
/// count is taken once per file (a fan-out count builds a set), not once
/// per comparison.
pub(crate) fn import_ranks(g: &crate::imports::ImportGraph) -> ImportRanks {
    use std::collections::{HashMap, HashSet};
    const TOP: usize = 12;
    let counted: Vec<RankedFile> = g
        .files()
        .into_iter()
        .map(|path| RankedFile {
            fan_in: g.fan_in(&path),
            fan_out: g.fan_out(&path),
            path,
        })
        .collect();
    let top = |count: fn(&RankedFile) -> usize| {
        let mut ranked: Vec<RankedFile> =
            counted.iter().filter(|f| count(f) > 0).cloned().collect();
        ranked.sort_unstable_by(|a, b| count(b).cmp(&count(a)).then_with(|| a.path.cmp(&b.path)));
        ranked.truncate(TOP);
        ranked
    };
    // A package once for each file that imports it, however many of its
    // statements do.
    let mut imported: HashMap<&str, usize> = HashMap::new();
    for file in &counted {
        let mut seen: HashSet<&str> = HashSet::new();
        for edge in g.imports(&file.path) {
            if let crate::imports::Target::External(name) = &edge.target
                && seen.insert(name.as_str())
            {
                *imported.entry(name.as_str()).or_default() += 1;
            }
        }
    }
    let mut externals: Vec<(String, usize)> = imported
        .into_iter()
        .map(|(name, files)| (name.to_string(), files))
        .collect();
    externals.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ImportRanks {
        files: counted.len(),
        internal_edges: g.internal_edge_count(),
        externals,
        by_fan_in: top(|f| f.fan_in),
        by_fan_out: top(|f| f.fan_out),
        all: counted,
    }
}

/// A symbol row in the call overlay: name + file:line + a trailing count.
pub(crate) fn call_symbol_row<'a>(
    app: &'a App,
    id: usize,
    trailing: String,
) -> Element<'a, Message> {
    let line = app.proj.project_calls.graph.node(id).line;
    call_symbol_row_at(app, id, trailing, line)
}

/// [`call_symbol_row`], said and opened at `line` of its function (where a
/// run stopped in it) rather than its first.
pub(crate) fn call_symbol_row_at<'a>(
    app: &'a App,
    id: usize,
    trailing: String,
    line: usize,
) -> Element<'a, Message> {
    let n = app.proj.project_calls.graph.node(id);
    button(
        row![
            text(n.name.clone()).size(ts::BODY).wrapping(Wrapping::None),
            space().width(6),
            text(format!("{}:{}", rel_of(app, &n.file), line))
                .size(ts::CAPTION)
                .color(theme::dim())
                .wrapping(Wrapping::None),
            space().width(Fill),
            text(trailing)
                .size(ts::CAPTION)
                .color(theme::dim())
                .wrapping(Wrapping::None),
        ]
        .align_y(iced::Center),
    )
    .style(theme::list_row(false))
    .width(Fill)
    // Left padding matches `section_header`'s so a row's name lines up with
    // the section title above it.
    .padding(LIST_ROW_PAD)
    .on_press(super::heard::row(
        || n.name.clone(),
        Message::Graph(GraphMsg::OverlayOpenAt {
            abs: n.file.clone(),
            line,
        }),
    ))
    .into()
}

pub(crate) fn project_calls_body(app: &App) -> Element<'_, Message> {
    let g = &app.proj.project_calls.graph;
    if let Some(nothing) = nothing_in(app, crate::Overlay::ProjectCalls) {
        return nothing.view();
    }

    // Something typed in its search: the functions it finds, in place of
    // the rankings.
    if !app.graph_search.trim().is_empty() {
        return calls_found_body(app, g);
    }

    // How many of each, the chips beside the title say (`listed`).
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    // What a check with the language servers left out, if anything.
    if let Some(missing) = app.precise_summary() {
        rows.push(text(missing).size(ts::CAPTION).color(theme::dim()).into());
    }

    // Ranking walks the whole graph (and, for the test filter, the symbol
    // index): memoized per graph and index generation instead of redone per
    // repaint.
    let summary = calls_summarized(app);
    let only = app.graph_only(crate::Overlay::ProjectCalls);

    // Most-called functions (hubs), unique names only so the counts mean something.
    if !summary.hubs.is_empty() {
        rows.push(section_header(
            if is_of_text(summary.functions, summary.passages) {
                tr!("Most Used")
            } else {
                tr!("Most Called (Unique Names)")
            },
        ));
        for &(id, callers) in &summary.hubs {
            rows.push(call_symbol_row(app, id, callers_said(g, id, callers)));
        }
    }

    let visits = trace_visits(app, g);
    let stopped = || {
        visits
            .iter()
            .filter(|visit| only.takes(&g.node(visit.0).file))
    };
    if stopped().next().is_some() {
        rows.push(section_header(tr!("Where the Last Debug Run Stopped")));
        for &(id, stops, line) in stopped().take(40) {
            rows.push(call_symbol_row_at(
                app,
                id,
                trn!("1 stop", "{n} stops", stops),
                line,
            ));
        }
    }

    if !summary.entries.is_empty() {
        rows.push(section_header(tr!(
            "Entry Points (main, routes, commands, handlers)"
        )));
        for &(id, kind) in summary.entries.iter().take(40) {
            rows.push(call_symbol_row(
                app,
                id,
                crate::i18n::lookup(kind).to_string(),
            ));
        }
        if summary.entries.len() > 40 {
            rows.push(
                container(
                    text(tr!("… and {n} more", n = summary.entries.len() - 40))
                        .size(ts::CAPTION)
                        .color(theme::dim()),
                )
                .padding([2.0, SECTION_INSET])
                .into(),
            );
        }
    }

    rows.extend(churn_rows(app));

    // What a document numbers or lists and its text never mentions.
    if !summary.unused.is_empty() {
        rows.push(section_header(tr!("Not Used")));
        for &id in summary.unused.iter().take(60) {
            let node = g.node(id);
            let language = crate::highlight::detect(&node.file);
            let kind = super::panes::kind_in_words(language, &node.kind).to_string();
            rows.push(call_symbol_row(app, id, kind));
        }
        if summary.unused.len() > 60 {
            rows.push(
                container(
                    text(tr!("… and {n} more", n = summary.unused.len() - 60))
                        .size(ts::CAPTION)
                        .color(theme::dim()),
                )
                .padding([2.0, SECTION_INSET])
                .into(),
            );
        }
    }

    let uncalled = &summary.uncalled;
    // (A project of documents has no code to be dead.)
    if summary.passages < summary.nodes {
        rows.push(section_header(tr!("Uncalled (Possibly Dead)")));
    }
    for &(id, out) in uncalled.iter().take(60) {
        // How many functions it calls, in the word its panel heads them
        // with — a root of code that runs, or a leaf nothing reaches. It
        // was "→2", and "→0" on most rows: an arrow to a number, read by
        // no one. One that calls nothing says nothing.
        let calls = if out > 0 {
            tr!("calls {n}", n = out).to_string()
        } else {
            String::new()
        };
        rows.push(call_symbol_row(app, id, calls));
    }
    if uncalled.len() > 60 {
        rows.push(
            container(
                text(tr!("… and {n} more", n = uncalled.len() - 60))
                    .size(ts::CAPTION)
                    .color(theme::dim()),
            )
            .padding([2.0, SECTION_INSET])
            .into(),
        );
    }

    scrollable(Column::with_children(rows).spacing(3).width(Fill))
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(iced::Length::Fill)
        .into()
}

/// How many call the node `id` of `g`: its callers — of a document's
/// passage, its uses.
fn callers_said(g: &crate::projectcalls::ProjectCallGraph, id: usize, callers: usize) -> String {
    if crate::highlight::is_document(&g.node(id).file) {
        trn!("1 use", "{n} uses", callers)
    } else {
        trn!("1 caller", "{n} callers", callers)
    }
}

/// The most rows the Call Graph's list shows of what its search finds.
const CALLS_FOUND_MOST: usize = 200;

/// The Call Graph's list while its search holds a query: every function of
/// the graph it finds — on the map or not, where a large project's map
/// holds a part of them — each with who calls it, and opened as any row
/// of the list is.
fn calls_found_body<'a>(
    app: &'a App,
    g: &'a crate::projectcalls::ProjectCallGraph,
) -> Element<'a, Message> {
    let found = calls_found(app, g);
    if found.is_empty() {
        return Nothing::found().view();
    }
    let mut rows: Vec<Element<'_, Message>> = found
        .iter()
        .take(CALLS_FOUND_MOST)
        .map(|&id| {
            let callers = g.node(id).caller_count();
            call_symbol_row(app, id, callers_said(g, id, callers))
        })
        .collect();
    if found.len() > CALLS_FOUND_MOST {
        rows.push(
            container(
                text(tr!("… and {n} more", n = found.len() - CALLS_FOUND_MOST))
                    .size(ts::CAPTION)
                    .color(theme::dim()),
            )
            .padding([2.0, SECTION_INSET])
            .into(),
        );
    }
    scrollable(Column::with_children(rows).spacing(3).width(Fill))
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(iced::Length::Fill)
        .into()
}

/// The functions of `g` the Call Graph's search finds, best first, as the
/// map's search ranks its nodes ([`graph_matches`]): a name that is the
/// query, then one that starts with it (or a part of it does — `total` of
/// `Cart::total`), then one that holds it, case aside; among each, the
/// most called first. A function is found by its name as it is called
/// from outside its owner, the map's label for it.
pub(crate) fn calls_found(
    app: &App,
    g: &crate::projectcalls::ProjectCallGraph,
) -> std::sync::Arc<Vec<usize>> {
    let revs = (app.proj.project_calls.graph_rev, app.proj.symbol_index_rev);
    let query = app.graph_search.trim().to_lowercase();
    // Among the functions of the language the graph is narrowed to.
    let only = app.graph_only(crate::Overlay::ProjectCalls);
    let memo = &app.proj.view_memo;
    memo.calls_found
        .get_or((revs.0, revs.1, only.clone(), query.clone()), || {
            if query.is_empty() {
                return Vec::new();
            }
            let names = memo.calls_names.get_or(revs, || calls_names(app, g));
            let mut found: Vec<(u8, usize)> = names
                .iter()
                .enumerate()
                .filter(|&(id, _)| only.takes(&g.node(id).file))
                .filter_map(|(id, name)| {
                    let parts = || name.split([':', '.']);
                    let rank = if *name == query || parts().any(|p| p == query) {
                        0
                    } else if name.starts_with(&query) || parts().any(|p| p.starts_with(&query)) {
                        1
                    } else if name.contains(&query) {
                        2
                    } else {
                        return None;
                    };
                    Some((rank, id))
                })
                .collect();
            found.sort_by(|&(ra, a), &(rb, b)| {
                let (na, nb) = (g.node(a), g.node(b));
                ra.cmp(&rb)
                    .then(nb.caller_count().cmp(&na.caller_count()))
                    .then_with(|| names[a].cmp(&names[b]))
                    .then_with(|| na.file.cmp(&nb.file))
                    .then(na.line.cmp(&nb.line))
            });
            found.into_iter().map(|(_, id)| id).collect()
        })
}

/// Each node of `g` as the Call Graph's search reads it: in lower case,
/// its name as it is called from outside its owner where the index knows
/// it (`SymbolEntry::shown_name`), else its name alone. By node id.
fn calls_names(app: &App, g: &crate::projectcalls::ProjectCallGraph) -> Vec<String> {
    use std::collections::HashMap;
    // A file's entries by name and line, built once per file: a file of a
    // thousand functions was searched a thousand times.
    let mut by_file: HashMap<&std::path::Path, HashMap<(&str, usize), &crate::index::SymbolEntry>> =
        HashMap::new();
    (0..g.node_count())
        .map(|id| {
            let node = g.node(id);
            let entries = by_file.entry(node.file.as_path()).or_insert_with(|| {
                app.proj
                    .symbol_index_by_file
                    .get(&node.file)
                    .map(|entries| {
                        entries
                            .iter()
                            .map(|e| ((e.name.as_str(), e.line), e))
                            .collect()
                    })
                    .unwrap_or_default()
            });
            entries
                .get(&(node.name.as_str(), node.line))
                .map_or_else(|| node.name.clone(), |e| e.shown_name())
                .to_lowercase()
        })
        .collect()
}

/// A project graph's English — an edge's label, a line of a node's detail,
/// as `clew_core::maps` writes them — in the reader's language: a phrase
/// the catalogs know (`extern_text::MAP_WORDS`), or one of the shapes below
/// around a name. Code (`pub use`, `select`, `gen_server:call`) and names
/// stay as written.
pub(crate) fn map_text(english: &str) -> String {
    let said = crate::i18n::lookup(english);
    if said != english {
        return said.to_string();
    }
    let number = |s: &str| s.parse::<usize>().ok();
    if let Some(n) = english.strip_prefix("base ").and_then(number) {
        return tr!("base {n}", n = n).to_string();
    }
    if let Some(n) = english.strip_suffix(" lemmas").and_then(number) {
        return trn!("1 lemma", "{n} lemmas", n).to_string();
    }
    if let Some(order) = english.strip_prefix("MRO: ") {
        return tr!("MRO: {order}", order = order).to_string();
    }
    if let Some(scope) = english.strip_prefix("scope: ") {
        return tr!("scope: {scope}", scope = scope).to_string();
    }
    if let Some(props) = english.strip_prefix("props: ") {
        return tr!("props: {props}", props = props).to_string();
    }
    // A store's parts (`clew_core::maps`' state map).
    if let Some(names) = english.strip_prefix("state: ") {
        return tr!("state: {names}", names = names).to_string();
    }
    if let Some(names) = english.strip_prefix("getters: ") {
        return tr!("getters: {names}", names = names).to_string();
    }
    if let Some(names) = english.strip_prefix("actions: ") {
        return tr!("actions: {names}", names = names).to_string();
    }
    if let Some(sources) = english.strip_prefix("reads ") {
        return tr!("reads {sources}", sources = sources).to_string();
    }
    if let Some(kind) = english
        .strip_prefix("supervisor (")
        .and_then(|k| k.strip_suffix(')'))
    {
        return tr!("supervisor ({kind})", kind = kind).to_string();
    }
    if let Some(name) = english.strip_prefix("alias of ") {
        return tr!("alias of {name}", name = name).to_string();
    }
    if let Some(target) = english.strip_prefix("delegate to ") {
        return tr!("delegate to {target}", target = target).to_string();
    }
    if let Some(module) = english.strip_prefix("imports ") {
        return tr!("imports {module}", module = module).to_string();
    }
    if let Some(lifetime) = english
        .strip_prefix("resolves to (")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return tr!("resolves to ({lifetime})", lifetime = lifetime).to_string();
    }
    if let Some((what, line)) = english.rsplit_once(" made at line ")
        && let Some(line) = number(line)
    {
        return tr!("{what} made at line {line}", what = what, line = line).to_string();
    }
    if let Some((project, system)) = english
        .strip_prefix("pulls in ")
        .and_then(|rest| rest.strip_suffix(" system headers"))
        .and_then(|rest| rest.split_once(" project files and "))
        && let (Some(project), Some(system)) = (number(project), number(system))
    {
        return tr!(
            "pulls in {project} project files and {system} system headers",
            project = project,
            system = system
        )
        .to_string();
    }
    // What a table has besides its columns (`clew_core::maps::sql`): the
    // words in the reader's language, the SQL as written.
    match english {
        "row level security" => return tr!("row level security").to_string(),
        "materialized" => return tr!("materialized").to_string(),
        _ => {}
    }
    if let Some(index) = english.strip_prefix("unique index ") {
        return tr!("unique index {index}", index = index).to_string();
    }
    if let Some(index) = english.strip_prefix("index ") {
        return tr!("index {index}", index = index).to_string();
    }
    if let Some(columns) = english
        .strip_prefix("primary key (")
        .and_then(|c| c.strip_suffix(')'))
    {
        return tr!("primary key ({columns})", columns = columns).to_string();
    }
    if let Some(columns) = english
        .strip_prefix("unique (")
        .and_then(|c| c.strip_suffix(')'))
    {
        return tr!("unique ({columns})", columns = columns).to_string();
    }
    if let Some(expression) = english
        .strip_prefix("check (")
        .and_then(|c| c.strip_suffix(')'))
    {
        return tr!("check ({expression})", expression = expression).to_string();
    }
    if let Some((name, rule)) = english
        .strip_prefix("policy ")
        .and_then(|p| p.split_once(": "))
    {
        return tr!("policy {name}: {rule}", name = name, rule = rule).to_string();
    }
    if let Some((name, when)) = english
        .strip_prefix("trigger ")
        .and_then(|p| p.split_once(": "))
    {
        return tr!("trigger {name}: {when}", name = name, when = when).to_string();
    }
    if let Some(tables) = english.strip_prefix("made from ") {
        return tr!("made from {tables}", tables = tables).to_string();
    }
    // A store's kind with its own id: `Pinia store (cart)` (`Pinia store ·
    // cart` from an older server). Last: a line in parentheses said above
    // has words of its own.
    if let Some((kind, id)) = kind_and_id(english) {
        let said = crate::i18n::lookup(kind);
        if said != kind {
            return format!("{said} ({id})");
        }
    }
    // A column's line: `id serial (primary key) → users`.
    match english.split_once(" (primary key)") {
        Some((column, rest)) => format!("{column} ({}){rest}", tr!("primary key")),
        None => english.to_string(),
    }
}

/// The type map's list: the types most others name, the base types with
/// the most subtypes, the types naming the most others, and the most
/// changed files. Each type row opens its definition. How many types and
/// relations there are, the chips beside its title say ([`listed`]).
pub(crate) fn project_types_body(app: &App) -> Element<'_, Message> {
    let g = &app.proj.type_graph;
    if let Some(nothing) = nothing_in(app, crate::Overlay::ProjectTypes) {
        return nothing.view();
    }
    // Something typed in its search: the types it finds, in place of the
    // rankings — which name a dozen each of a project's thousands.
    if !app.graph_search.trim().is_empty() {
        return types_found_body(app);
    }
    // How many of each, the chips beside the title say (`listed`). Each
    // ranking headed as the Import Graph's are, in the words its rows end
    // with: a heading said its ranking twice, once in brackets.
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    const TOP: usize = 12;
    // Of the language the graph is narrowed to.
    let only = app.graph_only(crate::Overlay::ProjectTypes);
    let among = |t: &crate::typegraph::TypeNode| only.takes(&t.file);
    let referenced = g.most_referenced_among(TOP, among);
    if !referenced.is_empty() {
        rows.push(section_header(tr!("Most Used")));
        for id in referenced {
            rows.push(type_row(
                app,
                id,
                tr!("used by {n}", n = g.used_by(id)).to_string(),
            ));
        }
    }
    let derived = g.most_derived_among(TOP, among);
    if !derived.is_empty() {
        rows.push(section_header(tr!("Base Types")));
        for id in derived {
            rows.push(type_row(
                app,
                id,
                trn!("1 subtype", "{n} subtypes", g.subtypes(id)),
            ));
        }
    }
    let dependent = g.most_dependent_among(TOP, among);
    if !dependent.is_empty() {
        rows.push(section_header(tr!("Uses the Most")));
        for id in dependent {
            rows.push(type_row(
                app,
                id,
                tr!("uses {n}", n = g.uses(id)).to_string(),
            ));
        }
    }
    rows.extend(churn_rows(app));
    scrollable(Column::with_children(rows).spacing(3).width(Fill))
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(iced::Length::Fill)
        .into()
}

/// A map in the Maps overlay's picker: its title. No count beside it: one
/// of its nodes counted only where they were all of one kind (a schema's
/// tables) — "Routes (6)" had counted three routes and their three
/// handlers — and the one map with a number read as if the others had
/// none, or nothing in them. What each holds is said under the picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MapChoice {
    pub(crate) id: String,
    pub(crate) title: String,
}

impl MapChoice {
    pub(crate) fn of(m: &clew_protocol::ProjectMap) -> MapChoice {
        MapChoice {
            id: m.id.clone(),
            title: m.title.clone(),
        }
    }
}

impl std::fmt::Display for MapChoice {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The title, from clew-core, in the reader's language.
        write!(out, "{}", map_title(&self.title))
    }
}

/// A map's title in the reader's language: `Database schema (db/tenant)`,
/// one of several databases', has its folder kept as written.
pub(crate) fn map_title(title: &str) -> String {
    let whole = crate::i18n::lookup(title);
    if whole != title {
        return whole.to_string();
    }
    match kind_and_id(title) {
        Some((what, whose)) => format!("{} ({whose})", crate::i18n::lookup(what)),
        None => crate::i18n::lookup(title).to_string(),
    }
}

/// `what (whose)` taken apart — and `what · whose`, as an older server
/// wrote it.
fn kind_and_id(said: &str) -> Option<(&str, &str)> {
    said.strip_suffix(')')
        .and_then(|s| s.rsplit_once(" ("))
        .or_else(|| said.split_once(" · "))
}

/// The picker of the project's maps, while there is more than one.
pub(crate) fn map_picker(app: &App) -> Option<Element<'_, Message>> {
    let maps = &app.proj.maps;
    let choices: Vec<MapChoice> = maps.iter().map(MapChoice::of).collect();
    let selected = app
        .selected_map_index()
        .and_then(|i| choices.get(i).cloned());
    match choices.len() {
        // While they are read, the body says so — once: the header said it
        // too, a line above.
        0 => None,
        _ => Some(
            // Each map said by its name; opened, walked and picked from by
            // the keys too. A drop-down as every one of the app is
            // (`form::pick`), its words at the inputs' size in a well as
            // tall as the search field of its header: in small words and a
            // well of two thirds that height it was a pill, a shape the
            // header has no other of.
            super::picker::picker(choices, selected, |c: MapChoice| {
                Message::Graph(GraphMsg::SelectMap(c.id))
            })
            .label(tr!("Graph"))
            .text_size(ts::BASE)
            .padding([0.0, MAP_PICKER_PAD_X])
            .height(GRAPH_FIELD_H)
            .into(),
        ),
    }
}

/// What the filter of the graph `overlay` lists: all of its languages,
/// ticked while none is; then each language it holds, the one with the
/// most first, ticked while the graph is narrowed to it — each with what
/// a press of it sends. Empty for a graph of one language, and for
/// Project Graphs: there is nothing to narrow.
pub(crate) fn language_rows(app: &App, overlay: crate::Overlay) -> Vec<(String, bool, Message)> {
    let languages = app.graph_languages(overlay);
    if languages.len() < 2 {
        return Vec::new();
    }
    let only = app.graph_only(overlay);
    let tick = |lang| Message::Graph(GraphMsg::ToggleLanguage(lang));
    std::iter::once((tr!("All Languages").to_string(), only.is_all(), tick(None)))
        .chain(languages.into_iter().map(|lang| {
            (
                crate::app::languages::language_name(lang).to_string(),
                only.0.contains(&lang),
                tick(Some(lang)),
            )
        }))
        .collect()
}

/// Which languages the graph open shows: an icon of its header, after
/// Fit to View's over the map and alone over a list (`graph_modal_frame`);
/// it narrows the map and the list alike. Its list ticks several: a proof
/// and the program it is of, read together, a paper left out. Lit while
/// it narrows; faded where the graph holds one language, with nothing to
/// leave out.
///
/// A project of several languages — a proof beside its paper, a server
/// beside its pages — drew them all as one map, the most linked 160 files
/// of the lot. Narrowed, the map, what is counted beside the title, the
/// list and its search are of the languages ticked.
///
/// It stood in the header between Heat and the switch from the map to
/// the list: a bare mark among switches, most often a faded one, that
/// belonged to neither. Then inside the search field, at its end. Beside
/// the header's other icon it is one of two.
///
/// Its mark says code: it was a funnel, which said that something is
/// narrowed and not by what, and then braces.
pub(crate) fn languages_filter(app: &App) -> Element<'_, Message> {
    let (rows, narrowed) = match app.proj.overlay {
        Some(overlay) => (
            language_rows(app, overlay),
            !app.graph_only(overlay).is_all(),
        ),
        None => (Vec::new(), false),
    };
    super::picker::ticks(Glyph::Code, tr!("Languages"), narrowed, rows).into()
}

/// The most nodes a section of a large project graph's list names, the
/// most nodes a graph has for its list to name every one, and the most
/// rows the list shows of what its search finds.
const MAP_RANKED_MOST: usize = 12;
const MAP_LIST_WHOLE: usize = 200;
const MAPS_FOUND_MOST: usize = 200;
/// The most room a row's end has for how its node is linked.
const MAP_ROW_END_W: f32 = 420.0;

/// A project graph's list, arranged ([`MapListed`]): how many other nodes
/// lead to each of its nodes and how many each leads to — two arrows
/// between a pair are one link, as a node's panel lists them
/// ([`map_links`]), and an arrow from a node to itself is none — and its
/// sections ([`map_arranged`]).
pub(crate) fn map_listed(app: &App, at: usize) -> std::sync::Arc<MapListed> {
    let key = (super::memo::Same(app.proj.maps.clone()), at);
    app.proj.view_memo.map_listed.get_or(key, || {
        app.proj.maps.get(at).map(map_arranged).unwrap_or_default()
    })
}

/// [`map_listed`], of `map`. Its sections are its kinds of node, each
/// kind's nodes the most linked first: every node of a graph small enough
/// to list ([`MAP_LIST_WHOLE`]) — a project's routes are read down, not
/// ranked — and of a larger one the first dozen of each kind. A graph's
/// kinds are mostly the two ends of its arrows — a trait is led to, a type
/// leads — so the most linked of a kind is the ranking the other graphs'
/// lists head "Most Imported": under those headings too, each list stood
/// twice. A large graph of one kind has no kinds to tell its arrows' ends
/// apart, and is ranked by them as the Type Graph is: the nodes the most
/// others lead to, and the ones that lead to the most.
pub(crate) fn map_arranged(map: &clew_protocol::ProjectMap) -> MapListed {
    let n = map.nodes.len();
    let arrow = |e: &clew_protocol::MapEdge| e.from != e.to && e.from < n && e.to < n;
    let mut pairs: Vec<(usize, usize)> = map
        .edges
        .iter()
        .filter(|e| arrow(e))
        .map(|e| (e.from, e.to))
        .collect();
    pairs.sort_unstable();
    pairs.dedup();
    let (mut from, mut to) = (vec![0usize; n], vec![0usize; n]);
    for &(a, b) in &pairs {
        to[a] += 1;
        from[b] += 1;
    }
    // The arrow of a node that leads to one other: the first of them that
    // says what it is.
    let mut only: Vec<Option<usize>> = vec![None; n];
    for (at, e) in map.edges.iter().enumerate().filter(|(_, e)| arrow(e)) {
        let unsaid = only[e.from].is_none_or(|held| map.edges[held].label.is_empty());
        if to[e.from] == 1 && unsaid && (only[e.from].is_none() || !e.label.is_empty()) {
            only[e.from] = Some(at);
        }
    }
    let linked = |i: usize| from[i] + to[i];
    // Each kind where the graph first has a node of it; among nodes as
    // linked, the graph's own order — routes as their router declares
    // them.
    let mut kinds: Vec<(String, Vec<usize>, usize)> = Vec::new();
    for (i, node) in map.nodes.iter().enumerate() {
        match kinds.iter_mut().find(|(kind, ..)| *kind == node.kind) {
            Some((_, ids, _)) => ids.push(i),
            None => kinds.push((node.kind.clone(), vec![i], 0)),
        }
    }
    for (_, ids, _) in &mut kinds {
        ids.sort_by(|&a, &b| linked(b).cmp(&linked(a)).then(a.cmp(&b)));
    }
    kinds.sort_by_key(|(_, ids, _)| std::cmp::Reverse(ids.first().map_or(0, |&i| linked(i))));
    let several = kinds.len() > 1;
    let name: Vec<String> = map.nodes.iter().map(|n| n.label.to_lowercase()).collect();
    let most = |count: &[usize]| -> Vec<usize> {
        let mut order: Vec<usize> = (0..n).filter(|&i| count[i] > 0).collect();
        order.sort_by(|&a, &b| {
            count[b]
                .cmp(&count[a])
                .then_with(|| name[a].cmp(&name[b]))
                .then(a.cmp(&b))
        });
        order.truncate(MAP_RANKED_MOST);
        order
    };
    let (mut most_from, mut most_to) = (Vec::new(), Vec::new());
    if n > MAP_LIST_WHOLE {
        if !several {
            (most_from, most_to) = (most(&from), most(&to));
        }
        // Ranked by its arrows' ends, a graph has no rows by kind — but
        // one with no arrow at all, which has nothing else to list.
        if most_from.is_empty() && most_to.is_empty() {
            for (_, ids, left_out) in &mut kinds {
                *left_out = ids.len().saturating_sub(MAP_RANKED_MOST);
                ids.truncate(MAP_RANKED_MOST);
            }
        } else {
            kinds.clear();
        }
    }
    MapListed {
        from,
        to,
        only,
        several,
        most_from,
        most_to,
        kinds,
    }
}

/// The nodes a project graph's search finds, best first, as the map's
/// search ranks its nodes ([`graph_matches`]) and the Type Graph's list
/// its types ([`types_found`]): a node whose name is the query, then one
/// whose name starts with it, then one whose name holds it, then one
/// whose file's path does, case aside; among each, the most linked first.
/// Every node of the graph, on the map or not.
pub(crate) fn maps_found(app: &App, at: usize) -> std::sync::Arc<Vec<usize>> {
    let query = app.graph_search.trim().to_lowercase();
    let key = (super::memo::Same(app.proj.maps.clone()), at, query.clone());
    app.proj.view_memo.maps_found.get_or(key, || {
        let Some(map) = app.proj.maps.get(at).filter(|_| !query.is_empty()) else {
            return Vec::new();
        };
        let listed = map_listed(app, at);
        let mut found: Vec<(u8, usize)> = map
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(id, n)| {
                let name = n.label.to_lowercase();
                let rank = if name == query {
                    0
                } else if name.starts_with(&query) {
                    1
                } else if name.contains(&query) {
                    2
                } else if n.file.to_lowercase().contains(&query) {
                    3
                } else {
                    return None;
                };
                Some((rank, id))
            })
            .collect();
        let linked = |id: usize| listed.from[id] + listed.to[id];
        found.sort_by(|&(ra, a), &(rb, b)| {
            ra.cmp(&rb)
                .then(linked(b).cmp(&linked(a)))
                .then_with(|| map.nodes[a].label.cmp(&map.nodes[b].label))
                .then(a.cmp(&b))
        });
        found.into_iter().map(|(_, id)| id).collect()
    })
}

/// How the node `id` of `map` is linked, at its row's end: how many
/// others lead to it, and what it leads to — the one node, after what the
/// arrow to it says, as it is read (`handled by → list_teas`, `impl →
/// Handler`), or how many. Nothing for a node linked with none. A route's
/// row said "links to 1" of the one thing a list of routes is read for.
fn links_said(map: &clew_protocol::ProjectMap, listed: &MapListed, id: usize) -> String {
    let count = |of: &[usize]| of.get(id).copied().unwrap_or(0);
    let mut said: Vec<String> = Vec::new();
    if count(&listed.from) > 0 {
        said.push(tr!("linked from {n}", n = count(&listed.from)).to_string());
    }
    let only = listed
        .only
        .get(id)
        .copied()
        .flatten()
        .and_then(|at| map.edges.get(at))
        .and_then(|edge| Some((edge, map.nodes.get(edge.to)?)));
    match only {
        Some((edge, other)) if edge.label.is_empty() => said.push(format!("→ {}", other.label)),
        Some((edge, other)) => said.push(format!("{} → {}", map_text(&edge.label), other.label)),
        None if count(&listed.to) > 0 => {
            said.push(tr!("links to {n}", n = count(&listed.to)).to_string())
        }
        None => {}
    }
    said.join(", ")
}

/// One node in a project graph's list, a row as a type is one of the Type
/// Graph's ([`type_row`]): its name, then quieter what kind of node it is
/// — where its section's heading has not said (`kind`) — and where it is,
/// and at its end how it is linked, in words; opens where it is defined.
/// One defined in no file (a trait of another crate) is no row to press,
/// as an external package is none of the Import Graph's. Its place gives
/// way to a long name and a long end, and is cut where it has no room.
fn map_node_row<'a>(
    root: &std::path::Path,
    n: &'a clew_protocol::MapNode,
    kind: bool,
    trailing: String,
) -> Element<'a, Message> {
    let quiet = |words: String| {
        text(words)
            .size(ts::CAPTION)
            .color(theme::dim())
            .wrapping(Wrapping::None)
    };
    let mut line = row![
        text(n.label.as_str())
            .size(ts::BODY)
            .wrapping(Wrapping::None)
    ]
    .align_y(iced::Center);
    if kind && !n.kind.is_empty() {
        line = line
            .push(space().width(6))
            .push(quiet(map_kind_label(&n.kind).to_string()));
    }
    let place = match n.file.is_empty() {
        true => String::new(),
        false => format!("{}:{}", n.file, n.line.max(1)),
    };
    let trailing =
        super::steady::elide_end(&trailing, ts::CAPTION, crate::fonts::UI, MAP_ROW_END_W);
    let line = line
        .push(space().width(6))
        .push(container(quiet(place)).width(Fill).clip(true))
        .push(space().width(6))
        .push(quiet(trailing));
    button(line)
        .style(theme::list_row(false))
        .width(Fill)
        .padding(LIST_ROW_PAD)
        .on_press_maybe((!n.file.is_empty()).then(|| {
            super::heard::row(
                || n.label.clone(),
                Message::Graph(GraphMsg::OverlayOpenAt {
                    abs: root.join(&n.file),
                    line: n.line.max(1),
                }),
            )
        }))
        .into()
}

/// A project graph's list, shaped as the other graphs' are: sections of
/// rows ([`map_arranged`]) — its nodes by kind, the most linked first, or
/// a large graph of one kind's two rankings — a row each, opening where
/// the node is defined, with how it is linked at its end. Its search finds
/// every node, in place of them. How many nodes and arrows it has, the
/// chips beside its title say ([`listed`]).
///
/// Each node had its fields, its detail and its arrows as lines of text
/// under its row: a page of them, no two rows in sight at once. A node's
/// arrows and what its graph says of it are in its panel on the map
/// ([`map_links`]), and a table's columns on its card.
pub(crate) fn project_maps_body(app: &App) -> Element<'_, Message> {
    let Some(at) = app.selected_map_index() else {
        return match nothing_in(app, crate::Overlay::ProjectMaps) {
            Some(nothing) => nothing.view(),
            None => space().into(),
        };
    };
    let root = app
        .proj
        .project
        .as_ref()
        .map(|p| p.root.clone())
        .unwrap_or_default();
    let map = &app.proj.maps[at];
    // Which graph it is, its picker says, and how many nodes and arrows,
    // the chips beside the title (`listed`). Its line on how to read it
    // stood over the list, a sentence no other graph's list has: its rows
    // say what its arrows are.
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    if let Some(e) = &app.proj.maps_error {
        rows.push(
            text(tr!("Could not read the graphs: {error}", error = e))
                .size(ts::CAPTION)
                .color(theme::warning())
                .into(),
        );
    }
    // A plugin's graph: whose it is, and how its build stands.
    if let Some(plugin) = app.shown_graph_plugin() {
        use crate::app::plugins::PluginMapStatus;
        let whose = tr!("Added by the plugin {plugin}", plugin = plugin);
        let status = app.plugin_map_status();
        // With nothing in it to list, what its plugin says of it is the
        // page's whole news: in its middle, and no more under it, as the
        // map says it ([`nothing_on_map`]).
        let said = match &status {
            _ if !map.nodes.is_empty() || app.proj.maps_error.is_some() => None,
            Some(PluginMapStatus::Building) => Some(tr!("Building This Graph…").to_string()),
            // Its answer in its own words, as a command's is shown.
            Some(PluginMapStatus::Said(said)) => Some(said.clone()),
            Some(PluginMapStatus::Built) => {
                Some(tr!("The Plugin Found Nothing to Draw").to_string())
            }
            _ => None,
        };
        if let Some(said) = said {
            let nothing = Nothing::of(Some(crate::Overlay::ProjectMaps), said);
            return match status {
                Some(PluginMapStatus::Building) => nothing.waiting().view(),
                _ => nothing.view(),
            };
        }
        rows.push(
            container(text(whose).size(ts::CAPTION).color(theme::dim()))
                .padding([0.0, SECTION_INSET])
                .into(),
        );
        match status {
            Some(PluginMapStatus::Failed(why)) => {
                rows.push(plugin_graph_failure(app, &why, !map.nodes.is_empty()));
            }
            // Its answer over the nodes of the last graph it gave.
            Some(PluginMapStatus::Said(said)) => {
                rows.push(
                    container(text(said).size(ts::BODY).color(theme::dim()))
                        .padding(8)
                        .into(),
                );
            }
            _ => {}
        }
    }
    let listed = map_listed(app, at);
    let row_of = |id: usize, kind: bool, trailing: String| {
        map.nodes
            .get(id)
            .map(|n| map_node_row(&root, n, kind, trailing))
    };
    let linked = |id: usize| links_said(map, &listed, id);
    if !app.graph_search.trim().is_empty() {
        // Something typed in its search: the nodes it finds, in place of
        // its sections — which name a part of a large graph.
        let found = maps_found(app, at);
        if found.is_empty() {
            return Nothing::found().view();
        }
        rows.extend(
            found
                .iter()
                .take(MAPS_FOUND_MOST)
                .filter_map(|&id| row_of(id, listed.several, linked(id))),
        );
        if found.len() > MAPS_FOUND_MOST {
            rows.push(more_row(found.len() - MAPS_FOUND_MOST));
        }
    } else {
        // Each ranking headed in the words its rows end with, as the
        // Import Graph's are.
        if !listed.most_from.is_empty() {
            rows.push(section_header(tr!("Most Linked To")));
            rows.extend(listed.most_from.iter().filter_map(|&id| {
                row_of(
                    id,
                    false,
                    tr!("linked from {n}", n = listed.from[id]).to_string(),
                )
            }));
        }
        if !listed.most_to.is_empty() {
            rows.push(section_header(tr!("Links the Most")));
            rows.extend(listed.most_to.iter().filter_map(|&id| {
                row_of(
                    id,
                    false,
                    tr!("links to {n}", n = listed.to[id]).to_string(),
                )
            }));
        }
        for (kind, ids, left_out) in &listed.kinds {
            // A kind of node, as clew-core names it ("table", "route");
            // a plugin's node may name none.
            rows.push(section_header(match kind.is_empty() {
                true => tr!("Other"),
                false => map_kind_label(kind),
            }));
            rows.extend(ids.iter().filter_map(|&id| row_of(id, false, linked(id))));
            if *left_out > 0 {
                rows.push(more_row(*left_out));
            }
        }
    }
    scrollable(Column::with_children(rows).spacing(3).width(Fill))
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(iced::Length::Fill)
        .into()
}

/// The most rows the Type Graph's list shows of the types its search
/// finds.
const TYPES_FOUND_MOST: usize = 200;

/// The Type Graph's list while its search holds a query: every type of
/// the graph it finds — on the map or not — each with how many use it,
/// where any does, and opened as any row of the list is.
fn types_found_body(app: &App) -> Element<'_, Message> {
    let g = &app.proj.type_graph;
    let found = types_found(app);
    if found.is_empty() {
        return Nothing::found().view();
    }
    let mut rows: Vec<Element<'_, Message>> = found
        .iter()
        .take(TYPES_FOUND_MOST)
        .map(|&id| {
            // One that nothing uses says nothing, as a function that calls
            // nothing does in the Call Graph's list.
            let used = match g.used_by(id) {
                0 => String::new(),
                n => tr!("used by {n}", n = n).to_string(),
            };
            type_row(app, id, used)
        })
        .collect();
    if found.len() > TYPES_FOUND_MOST {
        rows.push(more_row(found.len() - TYPES_FOUND_MOST));
    }
    scrollable(Column::with_children(rows).spacing(3).width(Fill))
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(iced::Length::Fill)
        .into()
}

/// The types the Type Graph's search finds, best first, as the map's
/// search ranks its nodes ([`graph_matches`]): a type whose name is the
/// query, then one whose name starts with it, then one whose name holds
/// it, then one whose file's path does, case aside; among each, the type
/// with the most relations first.
pub(crate) fn types_found(app: &App) -> std::sync::Arc<Vec<usize>> {
    let query = app.graph_search.trim().to_lowercase();
    // Among the types of the language the graph is narrowed to.
    let only = app.graph_only(crate::Overlay::ProjectTypes);
    app.proj.view_memo.types_found.get_or(
        (app.proj.type_graph_key, only.clone(), query.clone()),
        || {
            if query.is_empty() {
                return Vec::new();
            }
            let g = &app.proj.type_graph;
            let mut found: Vec<(u8, usize)> = g
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, t)| only.takes(&t.file))
                .filter_map(|(id, t)| {
                    let name = t.name.to_lowercase();
                    let rank = if name == query {
                        0
                    } else if name.starts_with(&query) {
                        1
                    } else if name.contains(&query) {
                        2
                    } else if t.rel.to_lowercase().contains(&query) {
                        3
                    } else {
                        return None;
                    };
                    Some((rank, id))
                })
                .collect();
            let related = |id: usize| g.fan_in(id) + g.fan_out(id);
            found.sort_by(|&(ra, a), &(rb, b)| {
                let (ta, tb) = (&g.nodes[a], &g.nodes[b]);
                ra.cmp(&rb)
                    .then(related(b).cmp(&related(a)))
                    .then_with(|| ta.name.cmp(&tb.name))
                    .then_with(|| ta.rel.cmp(&tb.rel))
                    .then(ta.line.cmp(&tb.line))
            });
            found.into_iter().map(|(_, id)| id).collect()
        },
    )
}

/// One type in the Type Graph's list, a row as a file is one of the
/// Import Graph's ([`import_path_row`]): its name, then quieter what kind
/// it is and its file, and at its end the count its section ranks it by,
/// in words; opens its definition. The count stood in the accent, the
/// colour of something to press, beside the same count in grey a list
/// away.
pub(crate) fn type_row(app: &App, id: usize, trailing: String) -> Element<'_, Message> {
    let t = &app.proj.type_graph.nodes[id];
    let quiet = |words: String| {
        text(words)
            .size(ts::CAPTION)
            .color(theme::dim())
            .wrapping(Wrapping::None)
    };
    button(
        row![
            text(t.name.clone()).size(ts::BODY).wrapping(Wrapping::None),
            space().width(6),
            quiet(t.kind.clone()),
            space().width(6),
            quiet(t.rel.clone()),
            space().width(Fill),
            quiet(trailing),
        ]
        .align_y(iced::Center),
    )
    .style(theme::list_row(false))
    .width(Fill)
    // Left padding matches `section_header`'s so a row's name lines up with
    // the section title above it.
    .padding(LIST_ROW_PAD)
    .on_press(super::heard::row(
        || t.name.clone(),
        Message::Graph(GraphMsg::OverlayOpenAt {
            abs: t.file.clone(),
            line: t.line,
        }),
    ))
    .into()
}

/// The project-calls overlay's rankings for graph `g`: the 15 most-called
/// functions with their caller counts, and the uncalled ones with their
/// callee counts. Test functions are left out of the uncalled list — they are
/// always "uncalled" (the harness invokes them, not project code), so they
/// would swamp it as false positives — and so is what the language reaches
/// without a call naming it ([`Unnamed::reaches`]). So are a document's
/// sections, which are read and not called: of a document, what is there
/// to be referred to and never is — a figure, a formula with a label, a
/// work of its bibliography — is a list of its own.
pub(crate) fn calls_summary(
    app: &App,
    g: &crate::projectcalls::ProjectCallGraph,
    only: &crate::app::Only,
) -> CallsSummary {
    // Of the languages the graph is narrowed to, where it is to some.
    let of = |id: usize| only.takes(&g.node(id).file);
    let ranked: Vec<usize> = (0..g.node_count()).filter(|&id| of(id)).collect();
    let passages = ranked
        .iter()
        .filter(|&&id| crate::highlight::is_document(&g.node(id).file))
        .count();
    let (functions, edges) = if only.is_all() {
        (g.function_count(), g.edge_count())
    } else {
        (
            ranked
                .iter()
                .filter(|&&id| !crate::projectcalls::calls_only(&g.node(id).kind))
                .count()
                .saturating_sub(passages),
            ranked
                .iter()
                .map(|&id| g.callees_of(id).iter().filter(|&&to| of(to)).count())
                .sum(),
        )
    };
    let is_test_node = |id: usize| {
        let n = g.node(id);
        app.proj
            .symbol_index_by_file
            .get(&n.file)
            .and_then(|syms| syms.iter().find(|s| s.name == n.name && s.line == n.line))
            .map(|s| s.is_test)
            .unwrap_or(false)
    };
    let entry_of = |id: usize| {
        let n = g.node(id);
        app.entry_kind_of(&n.file, &n.name)
    };
    let mut entries: Vec<(usize, crate::index::EntryKind)> = ranked
        .iter()
        .filter_map(|&id| entry_of(id).map(|kind| (id, kind)))
        .collect();
    entries.sort_by(|a, b| {
        a.1.cmp(&b.1)
            .then_with(|| g.node(a.0).name.cmp(&g.node(b.0).name))
            .then_with(|| g.node(a.0).line.cmp(&g.node(b.0).line))
    });
    let unnamed = Unnamed::of(app, g);
    CallsSummary {
        hubs: g
            .most_called(if only.is_all() { 15 } else { usize::MAX })
            .into_iter()
            .filter(|&id| of(id))
            .take(15)
            .map(|id| (id, g.node(id).caller_count()))
            .collect(),
        uncalled: g
            .uncalled()
            .into_iter()
            .filter(|&id| of(id))
            .filter(|&id| !crate::highlight::is_document(&g.node(id).file))
            .filter(|&id| !is_test_node(id) && entry_of(id).is_none())
            .filter(|&id| !unnamed.reaches(app, g, id))
            .map(|id| (id, g.node(id).callee_count()))
            .collect(),
        unused: unused_items(g).into_iter().filter(|&id| of(id)).collect(),
        entries: entries
            .into_iter()
            .map(|(id, kind)| (id, kind.label()))
            .collect(),
        nodes: ranked.len(),
        functions,
        passages,
        edges,
    }
}

/// The Call Graph's rankings and counts ([`calls_summary`]) of what it is
/// narrowed to. Ranking walks the whole graph (and, for the test filter,
/// the symbol index): memoized per graph and index generation and per
/// language, not redone per repaint.
pub(crate) fn calls_summarized(app: &App) -> std::sync::Arc<CallsSummary> {
    let g = &app.proj.project_calls.graph;
    let only = app.graph_only(crate::Overlay::ProjectCalls);
    app.proj.view_memo.calls_summary.get_or(
        (
            app.proj.project_calls.graph_rev,
            app.proj.symbol_index_rev,
            only.clone(),
        ),
        || calls_summary(app, g, &only),
    )
}

/// The figures, tables, formulas and cited works of the project's documents
/// that nothing refers to, by kind — the works, of which a bibliography has
/// many, last — then as they stand in their files.
fn unused_items(g: &crate::projectcalls::ProjectCallGraph) -> Vec<usize> {
    use clew_core::passages::{is_item, kind};
    let order = |of: &str| match of {
        kind::FIGURE => 0,
        kind::TABLE => 1,
        kind::LISTING => 2,
        kind::EQUATION => 3,
        _ => 4,
    };
    let mut unused: Vec<usize> = (0..g.node_count())
        .filter(|&id| is_item(&g.node(id).kind) && g.node(id).caller_count() == 0)
        .collect();
    unused.sort_by(|&a, &b| {
        let (a, b) = (g.node(a), g.node(b));
        (order(&a.kind), &a.file, a.line).cmp(&(order(&b.kind), &b.file, b.line))
    });
    unused
}

/// What the language reaches without a call naming it, for
/// [`Unnamed::reaches`]: the names any call site calls, and each called
/// method's class, by name.
struct Unnamed<'a> {
    called: std::collections::HashSet<&'a str>,
    called_in: std::collections::HashMap<&'a str, Vec<&'a str>>,
}

impl<'a> Unnamed<'a> {
    fn of(app: &'a App, g: &'a crate::projectcalls::ProjectCallGraph) -> Unnamed<'a> {
        let called = app
            .proj
            .calls_by_file
            .values()
            .flat_map(|c| c.calls.iter().map(|site| site.callee.as_str()))
            .collect();
        let mut called_in: std::collections::HashMap<&str, Vec<&str>> =
            std::collections::HashMap::new();
        for id in 0..g.node_count() {
            let n = g.node(id);
            if n.caller_count() == 0 {
                continue;
            }
            if let Some(class) = owner_of(app, &n.file, n.line) {
                called_in.entry(n.name.as_str()).or_default().push(class);
            }
        }
        Unnamed { called, called_in }
    }

    /// Whether node `id` of `g`, which no call in the graph reaches, is
    /// reached all the same, by the language rather than by a call naming it:
    /// - a Python property, read as an attribute (`order.amount`);
    /// - a Python special method (`__str__`, `__eq__`, `__enter__`), run by
    ///   the operation it stands for — and an `__init__`, run when its class
    ///   is called (`Inventory()`, `raise OutOfStock(...)`), when a call
    ///   anywhere names the class: a language server reports no call of it;
    /// - a method overriding one a call reaches (`rule.amount_off(...)` of a
    ///   `Discount` runs each subclass's), when another class's method of
    ///   the name is called.
    fn reaches(&self, app: &App, g: &crate::projectcalls::ProjectCallGraph, id: usize) -> bool {
        let node = g.node(id);
        let calls = app.proj.calls_by_file.get(&node.file);
        if calls.is_some_and(|c| c.accessed.contains(&node.line)) {
            return true;
        }
        let owner = owner_of(app, &node.file, node.line);
        let python = calls.is_some_and(|c| c.lang == crate::highlight::Lang::Python);
        let name = node.name.as_str();
        if python && name.len() > 4 && name.starts_with("__") && name.ends_with("__") {
            return match owner.filter(|_| name == "__init__") {
                Some(class) => self.called.contains(class),
                None => true,
            };
        }
        owner.is_some_and(|own| {
            self.called_in
                .get(name)
                .is_some_and(|classes| classes.iter().any(|&class| class != own))
        })
    }
}

/// The class the method defined at `line` of `file` belongs to, as the
/// index's call facts say.
fn owner_of<'a>(app: &'a App, file: &std::path::Path, line: usize) -> Option<&'a str> {
    app.proj
        .calls_by_file
        .get(file)
        .and_then(|c| c.owners.get(&line))
        .map(String::as_str)
}

/// The files the last debug run stopped in, for the map's rings; memoized
/// per trace revision. Every frame with a source counts, not only the
/// innermost: a file on the stack was run through.
pub(crate) fn trace_files(
    app: &App,
) -> std::sync::Arc<std::collections::HashSet<std::path::PathBuf>> {
    app.proj
        .view_memo
        .trace_files
        .get_or(app.debug.trace_rev, || {
            app.debug
                .trace
                .iter()
                .flat_map(|s| s.frames.iter().filter_map(|f| f.path.clone()))
                .collect()
        })
}

/// A function the last debug run stopped in: its node, how many stops, and
/// the line it first stopped on.
pub(crate) type TraceVisit = (usize, usize, usize);

/// The call graph's nodes the last run stopped in — the innermost frame
/// of each stop that the graph knows — with their stop counts, most first
/// then by name; memoized per graph and trace revision.
pub(crate) fn trace_visits(
    app: &App,
    g: &crate::projectcalls::ProjectCallGraph,
) -> std::sync::Arc<Vec<TraceVisit>> {
    app.proj.view_memo.trace_visits.get_or(
        (app.proj.project_calls.graph_rev, app.debug.trace_rev),
        || {
            // Each function the run stopped in: how often, and the line it
            // first stopped on — where its row opens. It opened the
            // function's first line, as the run's walkthrough once did.
            let mut counts: std::collections::HashMap<usize, (usize, usize)> =
                std::collections::HashMap::new();
            for stop in &app.debug.trace {
                let Some((id, line)) = stop.frames.iter().find_map(|f| {
                    let path = f.path.as_deref()?;
                    g.id_of(path, &crate::short_frame_name(&f.name))
                        .map(|id| (id, f.line))
                }) else {
                    continue;
                };
                counts.entry(id).or_insert((0, line)).0 += 1;
            }
            let mut visits: Vec<TraceVisit> = counts
                .into_iter()
                .map(|(id, (stops, line))| (id, stops, line))
                .collect();
            visits.sort_by(|a, b| {
                b.1.cmp(&a.1)
                    .then_with(|| g.node(a.0).name.cmp(&g.node(b.0).name))
                    .then_with(|| g.node(a.0).line.cmp(&g.node(b.0).line))
            });
            visits
        },
    )
}

/// The MOST CHANGED section of an overlay's list: the files with the most
/// commits over the recent history, each with its count and how long ago it
/// last changed, opening the file; a note while the history loads; nothing
/// for a project without git.
pub(crate) fn churn_rows(app: &App) -> Vec<Element<'_, Message>> {
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    let Some(churn) = app.proj.churn.as_deref() else {
        if app.proj.churn_loading {
            // The section and its mark once the wait has lasted: it is
            // read in a moment, mostly, and a project without git has
            // none — its heading came and went.
            rows.push(super::late::late(
                "churn",
                section_header(tr!("Most Changed")),
            ));
            rows.push(super::late::late(
                "churn",
                container(super::meter::working()).padding([2.0, SECTION_INSET]),
            ));
        }
        return rows;
    };
    // Of the language the graph over them is narrowed to.
    let only = app
        .proj
        .overlay
        .map(|overlay| app.graph_only(overlay))
        .unwrap_or_default();
    let changed = || {
        churn
            .top
            .iter()
            .filter(|f| only.takes(std::path::Path::new(&f.rel)))
    };
    if changed().next().is_none() {
        return rows;
    }
    rows.push(section_header(&trn!(
        "Most Changed (Last Commit)",
        "Most Changed (Last {n} Commits)",
        churn.commits
    )));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let root = app.proj.project.as_ref().map(|p| p.root.clone());
    for f in changed().take(CHURN_ROWS) {
        let path = std::path::Path::new(&f.rel);
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or(&f.rel);
        let dir = path
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .filter(|s| !s.is_empty());
        let mut line = row![text(name.to_string()).size(ts::BODY).color(theme::fg()),]
            .spacing(6)
            .align_y(iced::Center);
        if let Some(dir) = dir {
            line = line.push(text(dir).size(ts::CAPTION).color(theme::dim()));
        }
        line = line.push(space().width(Fill)).push(
            text(format!(
                "{}, {}",
                trn!("1 commit", "{n} commits", f.commits),
                crate::i18n::ago(f.last, now)
            ))
            .size(ts::CAPTION)
            // As any row's last words are: in the colour of its heat, red
            // down to orange, each read as a warning — and the order says
            // which changed most.
            .color(theme::dim()),
        );
        let abs = root
            .as_ref()
            .map_or_else(|| path.to_path_buf(), |r| r.join(path));
        rows.push(
            button(line)
                .style(theme::list_row(false))
                .width(Fill)
                .padding(LIST_ROW_PAD)
                .on_press(super::heard::row(
                    || path.display().to_string(),
                    Message::Graph(GraphMsg::OverlayOpenAt { abs, line: 1 }),
                ))
                .into(),
        );
    }
    rows
}

/// Files the MOST CHANGED section lists at most.
pub(crate) const CHURN_ROWS: usize = 12;

// -------------------------------------------------- explanation overlay

/// A kind of map node, as its list's heading says it: clew-core's word for
/// it, in the reader's language. The two that name something else elsewhere
/// (the debugger stops on a "step" and at an "entry") have headings of
/// their own.
fn map_kind_label(kind: &str) -> &str {
    match kind {
        "step" => tr!("Build Step"),
        "entry" => tr!("Entry Point"),
        other => crate::i18n::lookup(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphlayout::{LNode, Layout};
    use iced::Point;

    fn disc(index: usize, x: f32, y: f32, r: f32, depth: f32) -> Disc {
        Disc {
            x,
            y,
            r,
            depth,
            index,
        }
    }

    /// A label changing sides goes out on the one before it comes in on
    /// the other — never on both at once, which drew "pricing.py" twice
    /// beside its node — and is whole at either end.
    #[test]
    fn a_label_changing_sides_is_never_on_both() {
        assert_eq!(label_on_side(0.0), (false, 1.0));
        assert_eq!(label_on_side(1.0), (true, 1.0));
        assert_eq!(label_on_side(0.5).1, 0.0, "gone between");
        // The pointed-at node's label never goes: whole, on its way.
        for k in 0..=20 {
            let side = k as f32 / 20.0;
            assert_eq!(label_side_drawn(side, true), (side >= 0.5, 1.0));
            assert_eq!(label_side_drawn(side, false), label_on_side(side));
        }
        let mut last = None;
        for k in 0..=20 {
            let (left, share) = label_on_side(k as f32 / 20.0);
            assert!((0.0..=1.0).contains(&share));
            // One side at a time: the side turns once, through nothing.
            if let Some((was, was_share)) = last
                && was != left
            {
                assert!(was_share <= 0.11 && share <= 0.11, "both shown at {k}");
            }
            last = Some((left, share));
        }
    }

    /// E2-4: of two discs under the pointer, the one painted on top wins. In
    /// 2D every depth is equal and later nodes are painted over earlier ones;
    /// the old test kept the FIRST index, i.e. the node underneath.
    #[test]
    fn a_click_on_overlapping_discs_picks_the_one_on_top() {
        let flat = [
            disc(0, 100.0, 100.0, 8.0, 0.0),
            disc(1, 104.0, 100.0, 8.0, 0.0),
        ];
        assert_eq!(pick_node(Point::new(102.0, 100.0), &flat), Some(1));
        // In 3D the nearer disc is painted last, whatever its index.
        let deep = [
            disc(0, 100.0, 100.0, 8.0, 50.0),
            disc(1, 104.0, 100.0, 8.0, -50.0),
        ];
        assert_eq!(pick_node(Point::new(102.0, 100.0), &deep), Some(0));
    }

    /// E2-4: off every disc, the nearest one to the pointer wins — not the
    /// one nearest the camera, which is what the old test preferred.
    #[test]
    fn a_click_between_discs_picks_the_nearest_to_the_pointer() {
        let discs = [
            // Near the camera but farther from the pointer.
            disc(0, 100.0, 100.0, 3.0, 400.0),
            // Farther back but closest to the pointer.
            disc(1, 116.0, 100.0, 3.0, -400.0),
        ];
        assert_eq!(pick_node(Point::new(110.0, 100.0), &discs), Some(1));
    }

    #[test]
    fn a_click_far_from_every_disc_picks_nothing() {
        let discs = [disc(0, 100.0, 100.0, 5.0, 0.0)];
        assert_eq!(
            pick_node(Point::new(100.0 + 5.0 + HIT_SLOP + 1.0, 100.0), &discs),
            None
        );
        assert_eq!(
            pick_node(Point::new(100.0 + 5.0 + HIT_SLOP - 1.0, 100.0), &discs),
            Some(0)
        );
        assert_eq!(pick_node(Point::new(0.0, 0.0), &[]), None);
    }

    fn layout(n: usize) -> Layout {
        Layout {
            nodes: (0..n)
                .map(|i| LNode {
                    label: format!("file_{i}.rs"),
                    file: std::path::PathBuf::from(format!("/p/file_{i}.rs")),
                    line: 1,
                    x: (i as f32 * 0.37) % 1.0,
                    y: (i as f32 * 0.61) % 1.0,
                    weight: 1.0 + i as f32,
                    cyclic: false,
                    depth: 0.5,
                })
                .collect(),
            edges: (1..n).map(|i| (i - 1, i)).collect(),
            total: n,
            origin: Vec::new(),
        }
    }

    fn canvas(layout: &Layout, is_3d: bool, spin: bool) -> GraphCanvas<'_> {
        GraphCanvas::new(layout, 1, crate::Overlay::ProjectImports, true, is_3d, spin)
    }

    const BOUNDS: iced::Rectangle = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width: 700.0,
        height: 500.0,
    };

    /// A star of callers round what they call, laid out as the app lays
    /// its maps out.
    fn star(n: usize) -> Layout {
        let nodes = (0..n)
            .map(|i| crate::graphlayout::NodeInput {
                label: format!("file_{i}.rs"),
                file: std::path::PathBuf::from(format!("/p/file_{i}.rs")),
                line: 1,
                weight: if i == 0 { n as f32 } else { 1.0 },
                cyclic: false,
            })
            .collect();
        crate::graphlayout::layout(nodes, (1..n).map(|i| (i, 0)).collect())
    }

    /// A ring is drawn close on its node, and an edge stops short of it:
    /// the one the camera is on stood 3.5 off its disc, and its edges ran
    /// through it to the disc.
    #[test]
    fn a_ring_is_close_on_its_node_and_edges_stop_at_it() {
        let l = star(4);
        let mut c = canvas(&l, false, false);
        assert_eq!(c.ring_reach(0), 0.0, "no ring, nothing to stop at");
        c.lit = Some(Lit {
            found: vec![true, true, false, false],
            near: vec![false; 4],
            focus: Some(0),
            key: 1,
        });
        let outer = |(pad, width): (f32, f32)| pad + width / 2.0;
        assert_eq!(c.ring_reach(0), outer(FOCUS_RING));
        assert_eq!(c.ring_reach(1), outer(FOUND_RING));
        assert_eq!(c.ring_reach(2), 0.0);
        // Close: its inner edge a point off the disc, its outer within 3.
        let (pad, width) = FOCUS_RING;
        assert!(pad - width / 2.0 <= 1.0 && outer(FOCUS_RING) <= 3.0);
    }

    /// A graph opens where it rests, named: the first frame is the picture.
    /// Its nodes drew a third closer in the first third of a second while
    /// the framing caught up after them — the Call Graph shrank by an
    /// eighth and grew back as it opened — and its names faded in.
    #[test]
    fn a_graph_opens_where_it_rests() {
        for (n, is_3d) in [(6, true), (6, false), (40, true), (40, false)] {
            let l = star(n);
            let c = canvas(&l, is_3d, false);
            let mut st = GraphState::default();
            let start = std::time::Instant::now();
            let cursor = iced::advanced::mouse::Cursor::Unavailable;
            let moving = c.tick(&mut st, BOUNDS, start, cursor);
            assert!(!moving, "{n} nodes, 3D {is_3d}: still moving as it opens");
            assert!(graph_settled(&st));
            assert_eq!(st.label_alpha, st.label_target, "names fading in");
            assert!(st.label_alpha.iter().any(|&a| a > 0.0), "no node named");
            if !is_3d {
                assert!(st.pos.iter().all(|p| p[2] == 0.0), "a flat map with depth");
            }
            // Left alone, it stays as it opened.
            let opened = c.project_all(BOUNDS, &st);
            for f in 1..120 {
                let now = start + std::time::Duration::from_micros(16_667 * f);
                let _ = c.tick(&mut st, BOUNDS, now, cursor);
            }
            for (was, is) in opened.iter().zip(c.project_all(BOUNDS, &st)) {
                assert!(
                    (was.0 - is.0).abs() < 0.01 && (was.1 - is.1).abs() < 0.01,
                    "{n} nodes, 3D {is_3d}: moved after it opened, {was:?} to {is:?}"
                );
            }
            // And it is where the simulation rests, not where it was
            // seeded: the nodes have moved off the flat layout's places.
            let seeded = l.nodes.iter().zip(&st.pos).any(|(node, p)| {
                let x = (node.x - 0.5) * crate::graphlayout::WORLD;
                (p[0] - x).abs() > 1.0
            });
            assert!(seeded, "{n} nodes, 3D {is_3d}: drawn as seeded");
        }
    }

    /// Tick at 60 fps until the map reports rest; the frames it took.
    fn frames_to_rest(c: &GraphCanvas<'_>, st: &mut GraphState, limit: usize) -> Option<usize> {
        let start = std::time::Instant::now();
        (0..limit).find(|&f| {
            let now = start + std::time::Duration::from_micros(16_667 * f as u64);
            !c.tick(st, BOUNDS, now, iced::advanced::mouse::Cursor::Unavailable)
        })
    }

    /// E2-2: a map that is left alone comes to rest, reports it, and then
    /// stays quiet — it no longer asks for a frame forever.
    #[test]
    fn an_untouched_map_settles_and_stops_asking_for_frames() {
        let l = layout(6);
        let c = canvas(&l, true, false);
        let mut st = GraphState::default();
        // It opens at rest (`a_graph_opens_where_it_rests`); woken, it
        // moves for a while, then stops.
        assert_eq!(frames_to_rest(&c, &mut st, 5_000), Some(0));
        st.alpha = 0.5;
        let rest = frames_to_rest(&c, &mut st, 5_000).expect("the map never settled");
        assert!(rest > 10, "it settled before the physics even ran: {rest}");
        assert!(graph_settled(&st));
        // At rest nothing is recomputed: another tick moves nothing.
        let (yaw, alpha, pos) = (st.yaw, st.alpha, st.pos.clone());
        let later = std::time::Instant::now() + std::time::Duration::from_secs(600);
        assert!(!c.tick(
            &mut st,
            BOUNDS,
            later,
            iced::advanced::mouse::Cursor::Unavailable
        ));
        assert_eq!((st.yaw, st.alpha), (yaw, alpha));
        assert_eq!(st.pos, pos);
    }

    /// E2-2: a settled map whose layout CONTENT changed under the same node
    /// set (edges rebuilt, cycle rings re-marked in place) — a new revision,
    /// the same signature — redraws and relaxes onto it, then settles again;
    /// its cached scene used to keep the old edges and rings on screen.
    #[test]
    fn a_new_layout_revision_wakes_a_settled_map() {
        let l = layout(6);
        let mut st = GraphState::default();
        let first = GraphCanvas::new(&l, 1, crate::Overlay::ProjectImports, true, true, false);
        assert!(frames_to_rest(&first, &mut st, 5_000).is_some());
        let (sig, pos) = (st.sig, st.pos.clone());
        let later = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let cursor = iced::advanced::mouse::Cursor::Unavailable;
        assert!(!first.tick(&mut st, BOUNDS, later, cursor), "at rest");

        let edited = GraphCanvas::new(&l, 2, crate::Overlay::ProjectImports, true, true, false);
        assert!(
            edited.tick(&mut st, BOUNDS, later, cursor),
            "the edited layout was not redrawn"
        );
        assert_eq!(st.sig, sig, "the same nodes: no reseed");
        assert_eq!(st.pos.len(), pos.len());
        assert!(frames_to_rest(&edited, &mut st, 5_000).is_some());
    }

    /// Spinning is motion: it keeps the frames coming (and stops with it).
    #[test]
    fn a_spinning_map_never_settles() {
        let l = layout(4);
        let c = canvas(&l, true, true);
        let mut st = GraphState::default();
        assert_eq!(frames_to_rest(&c, &mut st, 600), None);
        assert!(st.spinning && !graph_settled(&st));
        // Spin turned off: it comes to rest.
        let still = canvas(&l, true, false);
        assert!(frames_to_rest(&still, &mut st, 5_000).is_some());
    }

    /// Flattening to 2D is animated, then over.
    #[test]
    fn switching_to_2d_settles_once_the_depth_is_flat() {
        let l = layout(5);
        let mut st = GraphState::default();
        assert!(frames_to_rest(&canvas(&l, true, false), &mut st, 5_000).is_some());
        let flat = canvas(&l, false, false);
        assert!(frames_to_rest(&flat, &mut st, 5_000).is_some());
        assert!(st.pos.iter().all(|p| p[2].abs() <= 0.5));
    }

    /// A small map names every node however it is turned: the depth fade
    /// took the farthest of three files' labels away, and the middle one's
    /// was faint.
    #[test]
    fn a_small_map_names_every_node() {
        let l = layout(3);
        let c = canvas(&l, true, false);
        let mut st = GraphState::default();
        assert!(frames_to_rest(&c, &mut st, 5_000).is_some());
        assert!(
            st.label_target.iter().all(|&t| t > 0.99),
            "{:?}",
            st.label_target
        );
        // A crowd still thins by depth.
        let crowd = layout(60);
        let c = canvas(&crowd, true, false);
        let mut st = GraphState::default();
        assert!(frames_to_rest(&c, &mut st, 20_000).is_some());
        assert!(st.label_target.iter().any(|&t| t < 0.5));
    }

    #[test]
    fn graph_settled_requires_every_kind_of_motion_to_be_over() {
        let mut st = GraphState::default();
        assert!(graph_settled(&st));
        st.alpha = 0.5;
        assert!(!graph_settled(&st));
        st.alpha = 0.0;
        st.drag = Drag::Orbit;
        assert!(!graph_settled(&st));
        st.drag = Drag::None;
        st.label_alpha = vec![0.3];
        st.label_target = vec![1.0];
        assert!(!graph_settled(&st), "a label still fading in");
        st.label_alpha = vec![1.0];
        assert!(graph_settled(&st));
        st.flattening = true;
        assert!(!graph_settled(&st));
    }

    /// A map that takes over another's state — the Overview's, where the
    /// Call Graph was — is not seen through the last one's camera: zoomed
    /// and panned, it drew its nodes far outside its frame, over the page.
    #[test]
    fn a_new_graph_is_not_seen_through_the_last_ones_camera() {
        let old = layout(8);
        let new = layout(3);
        let mut st = GraphState::default();
        let tick = |c: &GraphCanvas<'_>, st: &mut GraphState| {
            let _ = c.tick(
                st,
                BOUNDS,
                std::time::Instant::now(),
                iced::advanced::mouse::Cursor::Unavailable,
            );
        };
        tick(&canvas(&old, false, false), &mut st);
        st.zoom = 4.0;
        st.zoom_target = 4.0;
        st.pan = iced::Vector::new(300.0, -200.0);
        st.focus = Some(7);
        st.hold = Some(6);
        tick(&canvas(&new, false, false), &mut st);
        assert_eq!((st.zoom, st.zoom_target), (1.0, 1.0));
        assert_eq!(st.pan, iced::Vector::new(0.0, 0.0));
        assert_eq!((st.focus, st.hold), (None, None));
    }

    /// E2-4: a layout swapped in mid-drag (a rebuilt graph lands async) must
    /// not have its node `i` moved or opened on release — the index belonged
    /// to the old node set, and past its end it used to panic.
    #[test]
    fn a_drag_does_not_survive_a_reseed() {
        let old = layout(8);
        let new = layout(3);
        let mut st = GraphState::default();
        let _ = canvas(&old, false, false).tick(
            &mut st,
            BOUNDS,
            std::time::Instant::now(),
            iced::advanced::mouse::Cursor::Unavailable,
        );
        st.drag = Drag::Node(7, st.sig);
        let c = canvas(&new, false, false);
        let _ = c.tick(
            &mut st,
            BOUNDS,
            std::time::Instant::now(),
            iced::advanced::mouse::Cursor::Unavailable,
        );
        assert_eq!(st.drag, Drag::None, "reseeding ends the old drag");

        // A release carrying a stale node index opens nothing.
        st.drag = Drag::Node(7, st.sig);
        st.moved = 0.0;
        let release = iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
            iced::mouse::Button::Left,
        ));
        let action = <GraphCanvas<'_> as iced::widget::canvas::Program<Message>>::update(
            &c,
            &mut st,
            &release,
            BOUNDS,
            iced::advanced::mouse::Cursor::Unavailable,
        );
        let (published, _, _) = action.expect("the release is handled").into_inner();
        assert!(published.is_none(), "a stale index opened a node");
        assert!(c.open_message(7).is_none());
        assert!(c.open_message(2).is_some());
    }

    /// A click (press + release without moving) on a live node picks it —
    /// what it is, over the map — and a second click opens it: a first
    /// click closed the map on a node the reader may only have wanted to
    /// look at. A click off the nodes puts the picked one down.
    /// A click to pick a node leaves a map at rest at rest: held for a
    /// few frames, the node heated the map, and the rest moved under the
    /// pointer. A drag does heat it.
    #[test]
    fn a_click_on_a_node_leaves_the_map_at_rest() {
        let l = layout(3);
        let c = canvas(&l, false, false);
        let mut st = GraphState::default();
        let t0 = std::time::Instant::now();
        let none = iced::advanced::mouse::Cursor::Unavailable;
        let _ = c.tick(&mut st, BOUNDS, t0, none);
        st.alpha = 0.0;
        let (x, y, _, _) = c.node_screen(1, BOUNDS, &st);
        let at = iced::advanced::mouse::Cursor::Available(Point::new(x, y));
        let event = |e: iced::mouse::Event, st: &mut GraphState| {
            let _ = <GraphCanvas<'_> as iced::widget::canvas::Program<Message>>::update(
                &c,
                st,
                &iced::Event::Mouse(e),
                BOUNDS,
                at,
            );
        };
        event(
            iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left),
            &mut st,
        );
        for frame in 1..=3 {
            let _ = c.tick(
                &mut st,
                BOUNDS,
                t0 + std::time::Duration::from_millis(16 * frame),
                at,
            );
        }
        event(
            iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left),
            &mut st,
        );
        assert!(
            st.alpha <= ALPHA_REST,
            "a click heated the map: {}",
            st.alpha
        );
        // A drag heats it.
        event(
            iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left),
            &mut st,
        );
        event(
            iced::mouse::Event::CursorMoved {
                position: Point::new(x + 40.0, y + 30.0),
            },
            &mut st,
        );
        let _ = c.tick(
            &mut st,
            BOUNDS,
            t0 + std::time::Duration::from_millis(100),
            at,
        );
        assert!(st.alpha > ALPHA_REST, "a drag moves the map");
    }

    #[test]
    fn a_click_on_a_node_picks_it_and_a_second_opens_it() {
        let l = layout(3);
        let c = canvas(&l, false, false);
        let mut st = GraphState::default();
        let _ = c.tick(
            &mut st,
            BOUNDS,
            std::time::Instant::now(),
            iced::advanced::mouse::Cursor::Unavailable,
        );
        let (x, y, _, _) = c.node_screen(1, BOUNDS, &st);
        let at = iced::advanced::mouse::Cursor::Available(Point::new(x, y));
        let press =
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left));
        let release = iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
            iced::mouse::Button::Left,
        ));
        let click = |st: &mut GraphState, at| {
            let program = |e: &iced::Event, st: &mut GraphState| {
                <GraphCanvas<'_> as iced::widget::canvas::Program<Message>>::update(
                    &c, st, e, BOUNDS, at,
                )
            };
            let _ = program(&press, st);
            program(&release, st)
                .expect("the release is handled")
                .into_inner()
                .0
        };
        match click(&mut st, at) {
            Some(Message::Graph(GraphMsg::Picked(Some(pick)))) => {
                assert_eq!(pick.file, std::path::PathBuf::from("/p/file_1.rs"));
                assert!(matches!(
                    pick.open.as_deref(),
                    Some(Message::Graph(GraphMsg::OverlayOpenImports(_)))
                ));
            }
            other => panic!("expected the node to be picked, got {other:?}"),
        }
        match click(&mut st, at) {
            Some(Message::Graph(GraphMsg::OverlayOpenImports(file))) => {
                assert_eq!(file, std::path::PathBuf::from("/p/file_1.rs"))
            }
            other => panic!("expected the node to open, got {other:?}"),
        }
        // A click on nothing puts it down; the next on it picks it again.
        let off = iced::advanced::mouse::Cursor::Available(Point::new(2.0, 2.0));
        assert!(matches!(
            click(&mut st, off),
            Some(Message::Graph(GraphMsg::Picked(None)))
        ));
        assert!(matches!(
            click(&mut st, at),
            Some(Message::Graph(GraphMsg::Picked(Some(_))))
        ));
    }

    /// A frame at `at` ms past `t0`, the pointer where `cursor` says.
    fn frame_at(
        c: &GraphCanvas<'_>,
        st: &mut GraphState,
        t0: std::time::Instant,
        at: f64,
        cursor: iced::advanced::mouse::Cursor,
    ) {
        let now = t0 + std::time::Duration::from_secs_f64(at / 1000.0);
        let _ = c.tick(st, BOUNDS, now, cursor);
    }

    /// A node the pointer rests on eases the spin to a stop — no frame
    /// turning the camera much less than the one before — and holds it
    /// while the pointer stays by the node, which drifts on as the turn
    /// slows; the pointer gone, the spin picks up again as gently.
    #[test]
    fn a_hovered_node_eases_the_spin_to_a_stop_and_lets_it_go() {
        use iced::advanced::mouse::Cursor;
        let l = layout(8);
        let c = canvas(&l, true, true);
        let mut st = GraphState::default();
        let t0 = std::time::Instant::now();
        let mut t = 0.0;
        // The physics settled, the spin at its rate.
        while t < 12_000.0 {
            frame_at(&c, &mut st, t0, t, Cursor::Unavailable);
            t += 16.667;
        }
        assert!((st.yaw_vel - SPIN_RATE).abs() < 1e-3, "{}", st.yaw_vel);

        // Onto node 3.
        let (x, y, _, _) = c.node_screen(3, BOUNDS, &st);
        let on = Cursor::Available(iced::Point::new(x, y));
        let mut rates = vec![st.yaw_vel];
        for _ in 0..240 {
            frame_at(&c, &mut st, t0, t, on);
            t += 16.667;
            assert_eq!(st.hold, Some(3), "let go while the pointer stayed");
            rates.push(st.yaw_vel);
        }
        assert!(st.yaw_vel.abs() < 1e-3, "still turning: {}", st.yaw_vel);
        let steps: Vec<f32> = rates.windows(2).map(|w| w[0] - w[1]).collect();
        assert!(steps.iter().all(|d| *d >= -1e-6), "sped up on the way down");
        let jolt = steps.iter().cloned().fold(0.0f32, f32::max);
        assert!(jolt < SPIN_RATE * 0.1, "stopped with a jolt: {jolt}");

        // Off the node, past where it counts as hovered but still by it:
        // held. Farther: let go.
        let (x, y, _, persp) = c.node_screen(3, BOUNDS, &st);
        let r = node_radius(l.nodes[3].weight, persp);
        let by = iced::Point::new(x + r + HIT_SLOP + 6.0, y);
        assert_eq!(c.hit(by, BOUNDS, &st), None, "no node is hovered there");
        frame_at(&c, &mut st, t0, t, Cursor::Available(by));
        t += 16.667;
        assert_eq!(st.hold, Some(3), "let go by the node");
        let past = iced::Point::new(x + r + HOLD_SLACK + 6.0, y);
        if c.hit(past, BOUNDS, &st).is_none() {
            frame_at(&c, &mut st, t0, t, Cursor::Available(past));
            t += 16.667;
            assert_eq!(st.hold, None, "held from afar");
        }

        // Away: the spin comes back, as gently.
        let away = Cursor::Available(iced::Point::new(2.0, 2.0));
        let mut rates = vec![st.yaw_vel];
        for _ in 0..240 {
            frame_at(&c, &mut st, t0, t, away);
            t += 16.667;
            rates.push(st.yaw_vel);
        }
        assert_eq!(st.hold, None);
        assert!((st.yaw_vel - SPIN_RATE).abs() < 2e-3, "{}", st.yaw_vel);
        let steps: Vec<f32> = rates.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(steps.iter().all(|d| *d >= -1e-6));
        assert!(steps.iter().cloned().fold(0.0f32, f32::max) < SPIN_RATE * 0.1);
    }

    /// The spin keeps its pace through late frames: a second of it turns
    /// the camera as far at five frames a second as at sixty. Clamped as the
    /// physics step is, a late frame turned it less, and the next frames
    /// caught up — a stutter, then a spin.
    #[test]
    fn the_spin_keeps_its_pace_through_late_frames() {
        use iced::advanced::mouse::Cursor;
        let l = layout(8);
        let c = canvas(&l, true, true);
        let t0 = std::time::Instant::now();
        // A second of the spin, after the same warm-up, with a frame every
        // `gap` ms.
        let turned = |gap: f64| {
            let mut st = GraphState::default();
            let mut t = 0.0;
            while t < 12_000.0 {
                frame_at(&c, &mut st, t0, t, Cursor::Unavailable);
                t += 16.667;
            }
            let from = st.yaw;
            let end = t + 1000.0;
            while t < end {
                t += gap;
                frame_at(&c, &mut st, t0, t, Cursor::Unavailable);
            }
            st.yaw - from
        };
        let smooth = turned(16.667);
        let late = turned(200.0);
        assert!(
            (late - smooth).abs() < smooth * 0.05,
            "at 5 fps it turned {late}, at 60 fps {smooth}"
        );
    }

    /// A frame at `at` ms past `t0` as the canvas gets it: an update for the
    /// redraw, which also takes what the view changed (a search's focus).
    fn redraw_at(c: &GraphCanvas<'_>, st: &mut GraphState, t0: std::time::Instant, at: f64) {
        let now = t0 + std::time::Duration::from_secs_f64(at / 1000.0);
        let _ = <GraphCanvas<'_> as iced::widget::canvas::Program<Message>>::update(
            c,
            st,
            &iced::Event::Window(iced::window::Event::RedrawRequested(now)),
            BOUNDS,
            iced::advanced::mouse::Cursor::Unavailable,
        );
    }

    /// The search finds a name that is the query first, then one that
    /// starts with it — a part of its path counts — then one that holds it;
    /// the weightier first among each; case aside; nothing for nothing.
    #[test]
    fn the_search_finds_the_best_matches_first() {
        let mut l = layout(8);
        l.nodes[2].label = "src/pricing.py".into();
        l.nodes[3].label = "src/pricing_rules.py".into();
        l.nodes[4].label = "tests/test_pricing.py".into();
        l.nodes[5].label = "Pricing".into();
        assert_eq!(graph_matches(&l, "pricing"), [5, 2, 3, 4]);
        assert_eq!(graph_matches(&l, "PRICING_R"), [3]);
        assert_eq!(graph_matches(&l, "  "), Vec::<usize>::new());
        assert_eq!(graph_matches(&l, "nothing"), Vec::<usize>::new());
        // Among the same rank, the weightier first.
        assert_eq!(graph_matches(&l, "file"), [7, 6, 1, 0]);
    }

    /// What a search lights: what it found, and the node in focus with its
    /// neighbours — the rest is dimmed; nothing typed, nothing lit.
    #[test]
    fn the_search_lights_its_finds_and_the_focus_neighbours() {
        let l = layout(8);
        let c = canvas(&l, true, false).with_search("file_4", &graph_matches(&l, "file_4"), 0, 1);
        let lit = c.lit.as_ref().expect("a search");
        assert_eq!(lit.focus, Some(4));
        let on: Vec<usize> = (0..8).filter(|&i| lit.lit(i)).collect();
        assert_eq!(on, [3, 4, 5], "the found node and its neighbours");
        assert!(
            canvas(&l, true, false)
                .with_search(" ", &[], 0, 1)
                .lit
                .is_none()
        );
        // Round: the third of one match is that match.
        let c = canvas(&l, true, false).with_search("file_4", &graph_matches(&l, "file_4"), 2, 1);
        assert_eq!(c.lit.as_ref().unwrap().focus, Some(4));
    }

    /// The node lit as picked is the one the row over the map names: a
    /// search that moves the pick, or clears it, moves or puts out the
    /// light, whatever was clicked last. A pick that no longer names its
    /// node lights nothing; a map the app keeps no pick for lights its own.
    #[test]
    fn the_lit_node_is_the_one_the_pick_names() {
        let l = layout(8);
        let mut st = GraphState::default();
        st.sig = layout_sig(&l);
        st.picked = Some((2, st.sig));
        let pick = |i: usize| node_pick(&l, crate::Overlay::ProjectImports, i).unwrap();
        assert_eq!(canvas(&l, true, false).picked(&st), Some(2), "its own");
        let c = canvas(&l, true, false).with_pick(Some(&pick(5)));
        assert_eq!(c.picked(&st), Some(5), "the search's");
        let c = canvas(&l, true, false).with_pick(None);
        assert_eq!(c.picked(&st), None, "the search cleared");
        let mut stale = pick(5);
        stale.label = "gone.rs".into();
        let c = canvas(&l, true, false).with_pick(Some(&stale));
        assert_eq!(c.picked(&st), None, "not the node it named");
    }

    /// The camera goes to what the search found: centred, zoomed in, the
    /// spin held; the search cleared, back over the whole map, spinning.
    #[test]
    fn the_camera_flies_to_what_the_search_found() {
        let l = layout(8);
        let t0 = std::time::Instant::now();
        let mut st = GraphState::default();
        let mut t = 0.0;
        let plain = canvas(&l, true, true);
        while t < 12_000.0 {
            redraw_at(&plain, &mut st, t0, t);
            t += 16.667;
        }
        let found =
            canvas(&l, true, true).with_search("file_6", &graph_matches(&l, "file_6"), 0, 1);
        while t < 15_000.0 {
            redraw_at(&found, &mut st, t0, t);
            t += 16.667;
        }
        let (x, y, _, _) = found.node_screen(6, BOUNDS, &st);
        let mid = (BOUNDS.width / 2.0, BOUNDS.height / 2.0);
        assert!(
            (x - mid.0).abs() < 1.0 && (y - mid.1).abs() < 1.0,
            "not centred: {x},{y}"
        );
        assert!(st.zoom >= FOCUS_ZOOM - 1e-3, "not zoomed in: {}", st.zoom);
        assert!(st.yaw_vel.abs() < 1e-3, "still spinning");

        let cleared = canvas(&l, true, true).with_search("", &[], 0, 2);
        while t < 20_000.0 {
            redraw_at(&cleared, &mut st, t0, t);
            t += 16.667;
        }
        assert!((st.zoom - 1.0).abs() < 1e-3, "{}", st.zoom);
        assert!((st.yaw_vel - SPIN_RATE).abs() < 2e-3, "{}", st.yaw_vel);
        assert_eq!(st.focus, None);
    }

    /// A name too long for the panel's line may go on after any of its
    /// seams, and nowhere else: none at its end, none between the colons
    /// of a path, none where a space already is.
    #[test]
    fn a_long_name_breaks_at_its_seams() {
        let b = NAME_BREAK;
        assert_eq!(breakable("Cart::total"), format!("Cart::{b}total"));
        assert_eq!(
            breakable("test_real_embeddings"),
            format!("test_{b}real_{b}embeddings")
        );
        assert_eq!(breakable("app/mod.rs"), format!("app/{b}mod.{b}rs"));
        assert_eq!(breakable("main (a.rs)"), format!("main (a.{b}rs)"));
        assert_eq!(breakable("trailing_"), "trailing_");
        assert_eq!(breakable("a: b"), "a: b");
    }

    /// A node clicked on the map is picked where it is: its panel comes
    /// over the map's right side and no node moves — sent to the node
    /// clicked, the camera moved the whole map from under the pointer.
    /// Picked from a row of the panel, where it may be off the screen, it
    /// is brought to the middle of what the panel leaves, at the zoom it
    /// is seen at, eased there. Put down, the map stays again; and a node
    /// clicked where the panel will stand over it is brought out.
    #[test]
    fn a_click_leaves_the_map_where_it_is_and_a_row_sends_the_camera() {
        let l = layout(8);
        let t0 = std::time::Instant::now();
        let mut st = GraphState::default();
        let redraw = |c: &GraphCanvas<'_>, st: &mut GraphState, at: f64| {
            let now = t0 + std::time::Duration::from_secs_f64(at / 1000.0);
            let _ = <GraphCanvas<'_> as iced::widget::canvas::Program<Message>>::update(
                c,
                st,
                &iced::Event::Window(iced::window::Event::RedrawRequested(now)),
                BOUNDS,
                iced::advanced::mouse::Cursor::Unavailable,
            );
        };
        let far = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
        let at = |c: &GraphCanvas<'_>, st: &GraphState, i: usize| {
            let (x, y, _, _) = c.node_screen(i, BOUNDS, st);
            (x, y)
        };
        let all = |c: &GraphCanvas<'_>, st: &GraphState| -> Vec<(f32, f32)> {
            (0..8).map(|i| at(c, st, i)).collect()
        };
        let moved = |a: &[(f32, f32)], b: &[(f32, f32)]| {
            a.iter()
                .zip(b)
                .map(|(a, b)| far(*a, *b))
                .fold(0.0f32, f32::max)
        };
        // The middle of what the panel leaves of the map.
        let room = ((BOUNDS.width - NODE_PANEL_COVER) / 2.0, BOUNDS.height / 2.0);
        let mut t = 0.0;
        let none = canvas(&l, false, false).with_pick(None).with_panel(true);
        while t < 3_000.0 {
            redraw(&none, &mut st, t);
            t += 16.667;
        }
        let before = all(&none, &st);
        // The node farthest from where a row would bring it.
        let node = (0..8)
            .max_by(|&a, &b| far(before[a], room).total_cmp(&far(before[b], room)))
            .unwrap();
        let whole = far(before[node], room);
        assert!(whole > 80.0, "a way to go: {whole}");
        let pick = node_pick(&l, crate::Overlay::ProjectImports, node).unwrap();

        // Clicked on the map: picked, its panel over the map, nothing sent.
        let clicked = canvas(&l, false, false)
            .with_pick(Some(&pick))
            .with_panel(true);
        for _ in 0..90 {
            t += 16.667;
            redraw(&clicked, &mut st, t);
        }
        let shift = moved(&all(&clicked, &st), &before);
        assert!(shift < 0.5, "the map moved {shift} at a click");
        assert_eq!(st.focus, None);

        // Picked from a row: the camera is sent, and eases there.
        let sent = canvas(&l, false, false)
            .with_search("", &[], 0, 1)
            .with_pick(Some(&pick))
            .with_panel(true);
        t += 16.667;
        redraw(&sent, &mut st, t);
        let jumped = far(at(&sent, &st, node), before[node]);
        assert!(jumped < whole / 4.0, "jumped {jumped} of {whole}");
        while t < 8_000.0 {
            t += 16.667;
            redraw(&sent, &mut st, t);
        }
        let rest = far(at(&sent, &st, node), room);
        assert!(rest < 1.0, "not in the middle of the room left: {rest}");
        assert!((st.zoom - 1.0).abs() < 1e-3, "zoomed: {}", st.zoom);
        assert_eq!(st.focus, Some(node));

        // Put down: the panel goes, and nothing moves for it.
        let there = all(&sent, &st);
        let put_down = canvas(&l, false, false)
            .with_search("", &[], 0, 1)
            .with_pick(None)
            .with_panel(true);
        for _ in 0..120 {
            t += 16.667;
            redraw(&put_down, &mut st, t);
        }
        let shift = moved(&all(&put_down, &st), &there);
        assert!(shift < 0.5, "the map moved {shift} as the panel went");

        // Another clicked on the map: still nothing moves.
        let other = (0..8).find(|&i| i != node).unwrap();
        let pick = node_pick(&l, crate::Overlay::ProjectImports, other).unwrap();
        let clicked = canvas(&l, false, false)
            .with_search("", &[], 0, 1)
            .with_pick(Some(&pick))
            .with_panel(true);
        for _ in 0..120 {
            t += 16.667;
            redraw(&clicked, &mut st, t);
        }
        let shift = moved(&all(&clicked, &st), &there);
        assert!(shift < 0.5, "the map moved {shift} at a click");
    }

    /// A node clicked where its panel is about to stand over it is
    /// brought out to the middle of the rest; one clicked clear of it is
    /// left where it is.
    #[test]
    fn a_node_the_panel_would_cover_is_brought_out() {
        let l = layout(8);
        let t0 = std::time::Instant::now();
        let mut st = GraphState::default();
        let c = canvas(&l, false, false).with_pick(None).with_panel(true);
        let mut t = 0.0;
        while t < 3_000.0 {
            frame_at(
                &c,
                &mut st,
                t0,
                t,
                iced::advanced::mouse::Cursor::Unavailable,
            );
            t += 16.667;
        }
        let edge = BOUNDS.width - NODE_PANEL_COVER;
        let xs: Vec<f32> = (0..8).map(|i| c.node_screen(i, BOUNDS, &st).0).collect();
        let under = (0..8)
            .filter(|&i| xs[i] > edge + 20.0)
            .max_by(|&a, &b| xs[a].total_cmp(&xs[b]))
            .expect("a node on the map's right side");
        let clear = (0..8)
            .filter(|&i| xs[i] < edge - 40.0)
            .min_by(|&a, &b| xs[a].total_cmp(&xs[b]))
            .expect("a node on the map's left side");
        assert!(c.covered(&st, BOUNDS, under) && !c.covered(&st, BOUNDS, clear));
        let click = |st: &mut GraphState, i: usize| {
            let (x, y, _, _) = c.node_screen(i, BOUNDS, st);
            let at = iced::advanced::mouse::Cursor::Available(Point::new(x, y));
            for event in [
                iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left),
                iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left),
            ] {
                let _ = <GraphCanvas<'_> as iced::widget::canvas::Program<Message>>::update(
                    &c,
                    st,
                    &iced::Event::Mouse(event),
                    BOUNDS,
                    at,
                );
            }
        };
        click(&mut st, clear);
        assert_eq!(st.focus, None, "clear of the panel: left where it is");
        // Put down, then the one the panel would stand over.
        st.picked = None;
        click(&mut st, under);
        assert_eq!(st.focus, Some(under));
        let pick = node_pick(&l, crate::Overlay::ProjectImports, under).unwrap();
        let open = canvas(&l, false, false)
            .with_pick(Some(&pick))
            .with_panel(true);
        while t < 8_000.0 {
            frame_at(
                &open,
                &mut st,
                t0,
                t,
                iced::advanced::mouse::Cursor::Unavailable,
            );
            t += 16.667;
        }
        let (x, y, _, _) = open.node_screen(under, BOUNDS, &st);
        assert!(
            (x - edge / 2.0).abs() < 1.0 && (y - BOUNDS.height / 2.0).abs() < 1.0,
            "at {x}, {y}"
        );
        // Open, the panel is what is clicked there: nothing is under it.
        assert!(!open.covered(&st, BOUNDS, clear) && !open.covered(&st, BOUNDS, under));
    }

    /// A search typed before the map was first drawn — while the graph was
    /// laid out — still sends the camera to its match: the first frame's
    /// reseed went to it, not over the whole map.
    #[test]
    fn a_search_typed_before_the_map_is_drawn_is_flown_to() {
        let l = layout(8);
        let t0 = std::time::Instant::now();
        let mut st = GraphState::default();
        let found = canvas(&l, true, true).with_search("file_6", &[6], 0, 1);
        let mut t = 0.0;
        while t < 4_000.0 {
            redraw_at(&found, &mut st, t0, t);
            t += 16.667;
        }
        assert_eq!(st.focus, Some(6));
        assert!(st.zoom >= FOCUS_ZOOM - 1e-3, "not zoomed in: {}", st.zoom);
        let (x, y, _, _) = found.node_screen(6, BOUNDS, &st);
        assert!(
            (x - BOUNDS.width / 2.0).abs() < 1.0 && (y - BOUNDS.height / 2.0).abs() < 1.0,
            "not centred: {x},{y}"
        );
    }

    /// What the map lights is the list its header counts: a match the
    /// label search would not find (a function's file, on the Call Graph)
    /// is lit and flown to all the same.
    #[test]
    fn the_map_lights_the_list_the_header_counts() {
        let l = layout(8);
        let c = canvas(&l, true, false).with_search("deser", &[2], 0, 1);
        let lit = c.lit.as_ref().expect("a search");
        assert_eq!(lit.focus, Some(2));
        assert!(lit.found[2]);
        // An index past the map is not one of its nodes.
        let c = canvas(&l, true, false).with_search("x", &[99], 0, 1);
        assert_eq!(c.lit.as_ref().unwrap().focus, None);
    }

    /// Fit puts the camera back where it starts: zoom, pan and turn.
    #[test]
    fn fit_puts_the_camera_back() {
        let l = layout(3);
        let mut st = GraphState {
            zoom_target: 3.0,
            pan: iced::Vector::new(120.0, -40.0),
            pan_3d: iced::Vector::new(-60.0, 25.0),
            yaw: 2.0,
            ..Default::default()
        };
        let c = canvas(&l, true, false).with_fit(1);
        let redraw = iced::Event::Window(iced::window::Event::RedrawRequested(
            std::time::Instant::now(),
        ));
        let _ = <GraphCanvas<'_> as iced::widget::canvas::Program<Message>>::update(
            &c,
            &mut st,
            &redraw,
            BOUNDS,
            iced::advanced::mouse::Cursor::Unavailable,
        );
        assert_eq!(st.zoom_target, 1.0);
        assert_eq!(st.pan, iced::Vector::new(0.0, 0.0));
        assert_eq!(st.pan_3d, iced::Vector::new(0.0, 0.0));
        assert!((st.yaw - 0.6).abs() < 0.2, "{}", st.yaw);
        // Once: it is not put back again until asked.
        st.zoom_target = 2.0;
        let _ = <GraphCanvas<'_> as iced::widget::canvas::Program<Message>>::update(
            &c,
            &mut st,
            &redraw,
            BOUNDS,
            iced::advanced::mouse::Cursor::Unavailable,
        );
        assert_eq!(st.zoom_target, 2.0);
    }

    /// Where each node is drawn.
    fn on_screen(c: &GraphCanvas<'_>, st: &GraphState) -> Vec<(f32, f32)> {
        (0..c.layout.nodes.len())
            .map(|i| {
                let p = c.node_screen(i, BOUNDS, st);
                (p.0, p.1)
            })
            .collect()
    }

    /// Ticks `frames` frames at 60 fps, the first `from` frames after
    /// `t0`: how far the node that moved most moved in each.
    fn steps(
        c: &GraphCanvas<'_>,
        st: &mut GraphState,
        t0: std::time::Instant,
        from: usize,
        frames: usize,
    ) -> Vec<f32> {
        let mut last = on_screen(c, st);
        (from..from + frames)
            .map(|f| {
                let now = t0 + std::time::Duration::from_micros(16_667 * f as u64);
                let _ = c.tick(st, BOUNDS, now, iced::advanced::mouse::Cursor::Unavailable);
                let here = on_screen(c, st);
                let most = here
                    .iter()
                    .zip(&last)
                    .map(|(a, b)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt())
                    .fold(0.0f32, f32::max);
                last = here;
                most
            })
            .collect()
    }

    /// The sharpest change of speed between two frames, px per frame, from
    /// a speed of `before`.
    fn jolt(before: f32, steps: &[f32]) -> f32 {
        std::iter::once(before)
            .chain(steps.iter().copied())
            .collect::<Vec<_>>()
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    }

    /// A map left to settle in the mode asked for, and when it got there.
    fn settled(l: &Layout, is_3d: bool) -> (GraphState, std::time::Instant, usize) {
        let mut st = GraphState::default();
        let t0 = std::time::Instant::now();
        let c = canvas(l, is_3d, false);
        let _ = steps(&c, &mut st, t0, 0, 1500);
        assert!(graph_settled(&st), "the map did not settle");
        (st, t0, 1500)
    }

    /// Switching between 3D and 2D moves the camera: it gathers speed and
    /// settles — no frame jumps. It used to snap the whole picture in one
    /// frame (over 100 px), the "flattening" after it unseen.
    #[test]
    fn switching_between_3d_and_2d_is_a_camera_move_not_a_jump() {
        let l = layout(40);
        let (mut st, t0, f) = settled(&l, true);
        let to_2d = steps(&canvas(&l, false, false), &mut st, t0, f, 60);
        assert!(to_2d[0] < 1.0, "it starts gently: {to_2d:?}");
        assert!(jolt(0.0, &to_2d) < 2.5, "{to_2d:?}");
        assert!(
            to_2d[40..].iter().all(|&d| d < 0.05),
            "and arrives: {to_2d:?}"
        );
        let _ = steps(&canvas(&l, false, false), &mut st, t0, f + 60, 900);
        assert!(graph_settled(&st));
        assert_eq!(st.dim, 0.0);
        let to_3d = steps(&canvas(&l, true, false), &mut st, t0, f + 960, 60);
        assert!(to_3d[0] < 1.5, "{to_3d:?}");
        assert!(jolt(0.0, &to_3d) < 3.0, "{to_3d:?}");
    }

    /// A step of the wheel eases the zoom in and settles on what was asked;
    /// flat, the point under the pointer stays where it is.
    #[test]
    fn the_wheel_zoom_eases_and_keeps_the_point_under_the_pointer() {
        let l = layout(40);
        let (mut st, t0, f) = settled(&l, false);
        let c = canvas(&l, false, false);
        let (x, y, _, _) = c.node_screen(7, BOUNDS, &st);
        let at = iced::advanced::mouse::Cursor::Available(Point::new(x, y));
        let wheel = iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
            delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
        });
        let _ = <GraphCanvas<'_> as iced::widget::canvas::Program<Message>>::update(
            &c, &mut st, &wheel, BOUNDS, at,
        );
        assert_eq!(st.zoom, 1.0, "not at once");
        let zoom = steps(&c, &mut st, t0, f, 60);
        assert!(zoom[0] < 2.0, "it starts gently: {zoom:?}");
        assert!(jolt(0.0, &zoom) < 2.5, "{zoom:?}");
        assert!(graph_settled(&st), "settled");
        assert!((st.zoom - 1.12).abs() < 1e-4, "{}", st.zoom);
        let (x2, y2, _, _) = c.node_screen(7, BOUNDS, &st);
        assert!(
            (x2 - x).abs() < 0.5 && (y2 - y).abs() < 0.5,
            "the node under the pointer moved: ({x}, {y}) → ({x2}, {y2})"
        );
    }

    /// A node grabbed in a still 3D map stays under the pointer, held still
    /// or pulled out: the camera holds its framing while the node is held.
    /// The grab used to re-centre the picture on the pivot, as a turn does,
    /// sliding the node out from under a pointer held still, and the camera
    /// followed a node pulled out.
    #[test]
    fn a_node_held_in_a_still_3d_map_stays_under_the_pointer() {
        let l = layout(40);
        let (mut st, t0, f) = settled(&l, true);
        assert!(
            st.shift.0.abs() + st.shift.1.abs() > 1.0,
            "precondition: at rest the picture is centred off the pivot: {:?}",
            st.shift
        );
        let c = canvas(&l, true, false);
        let (x, y, _, _) = c.node_screen(7, BOUNDS, &st);
        let program = |e: &iced::Event, st: &mut GraphState, at: Point| {
            <GraphCanvas<'_> as iced::widget::canvas::Program<Message>>::update(
                &c,
                st,
                e,
                BOUNDS,
                iced::advanced::mouse::Cursor::Available(at),
            )
        };
        let press =
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left));
        let _ = program(&press, &mut st, Point::new(x, y));
        let Drag::Node(i, _) = st.drag else {
            panic!("the press grabbed no node: {:?}", st.drag);
        };
        let (x, y, _, _) = c.node_screen(i, BOUNDS, &st);
        let _ = steps(&c, &mut st, t0, f, 60);
        let (x1, y1, _, _) = c.node_screen(i, BOUNDS, &st);
        assert!(
            (x1 - x).abs() < 0.5 && (y1 - y).abs() < 0.5,
            "held still, the node slid from ({x}, {y}) to ({x1}, {y1})"
        );
        // Pulled out toward the frame's edge, then held there.
        let out = Point::new(x + 120.0 * (x - BOUNDS.width / 2.0).signum(), y);
        let moved = iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: out });
        let _ = program(&moved, &mut st, out);
        let _ = steps(&c, &mut st, t0, f + 60, 60);
        let (x2, y2, _, _) = c.node_screen(i, BOUNDS, &st);
        assert!(
            (x2 - out.x).abs() < 0.5 && (y2 - out.y).abs() < 0.5,
            "pulled out to {out:?}, the node is drawn at ({x2}, {y2})"
        );
    }

    /// The idle spin gathers speed when switched on and coasts to a stop
    /// when switched off — the re-centring that goes with each riding a
    /// spring; a map woken from rest takes one frame's step, not the whole
    /// pause's.
    #[test]
    fn the_spin_starts_and_stops_without_a_jolt() {
        let l = layout(40);
        let (mut st, t0, f) = settled(&l, true);
        let on = steps(&canvas(&l, true, true), &mut st, t0, f + 600, 240);
        // Starting, the camera also moves from centring the picture at rest
        // to centring the turn: both from rest, on a spring.
        assert!(on[0] < 0.3, "{:?}", &on[..4]);
        assert!(jolt(0.0, &on) < 0.5, "{on:?}");
        let off = steps(&canvas(&l, true, false), &mut st, t0, f + 840, 600);
        assert!(jolt(on[on.len() - 1], &off) < 0.05, "{:?}", &off[..4]);
        assert_eq!(off.last(), Some(&0.0), "it came to rest");
        assert!(graph_settled(&st));
    }

    /// At rest the whole map is in its frame and centred in it: flat, its
    /// box fills the frame inside the padding; in 3D every node stays inside
    /// at any angle. The type map once ran off the top and bottom.
    #[test]
    fn a_map_at_rest_is_whole_and_centred_in_its_frame() {
        let l = layout(40);
        let (st, _, _) = settled(&l, false);
        let shown = on_screen(&canvas(&l, false, false), &st);
        let (lo_x, lo_y, hi_x, hi_y) = shown.iter().fold(
            (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
            |(a, b, c, d), p| (a.min(p.0), b.min(p.1), c.max(p.0), d.max(p.1)),
        );
        assert!(lo_x >= GRAPH_PAD - 0.5 && hi_x <= BOUNDS.width - GRAPH_PAD + 0.5);
        assert!(lo_y >= GRAPH_PAD - 0.5 && hi_y <= BOUNDS.height - GRAPH_PAD + 0.5);
        assert!(((lo_x + hi_x) / 2.0 - BOUNDS.width / 2.0).abs() < 1.0);
        assert!(((lo_y + hi_y) / 2.0 - BOUNDS.height / 2.0).abs() < 1.0);
        let filled = (hi_x - lo_x) / (BOUNDS.width - 2.0 * GRAPH_PAD);
        let filled = filled.max((hi_y - lo_y) / (BOUNDS.height - 2.0 * GRAPH_PAD));
        assert!(filled > 0.99, "it fills the frame: {filled}");

        // A 3D camera at rest: what it shows is centred.
        let (st, _, _) = settled(&l, true);
        let shown = on_screen(&canvas(&l, true, false), &st);
        let (lo_x, lo_y, hi_x, hi_y) = shown.iter().fold(
            (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
            |(a, b, c, d), p| (a.min(p.0), b.min(p.1), c.max(p.0), d.max(p.1)),
        );
        assert!(
            ((lo_x + hi_x) / 2.0 - BOUNDS.width / 2.0).abs() < 1.0,
            "{lo_x}..{hi_x}"
        );
        assert!(
            ((lo_y + hi_y) / 2.0 - BOUNDS.height / 2.0).abs() < 1.0,
            "{lo_y}..{hi_y}"
        );

        // Spinning, it frames the whole turn.
        let mut st = GraphState::default();
        let t0 = std::time::Instant::now();
        let c = canvas(&l, true, true);
        let _ = steps(&c, &mut st, t0, 0, 1500);
        assert!(
            st.shift.0.abs() < 0.05 && st.shift.1.abs() < 0.05,
            "{:?}",
            st.shift
        );
        // Every angle the camera can take — a whole turn of the spin, at
        // every tilt: always inside the padding, and out to its edge on one
        // axis at some angle — the frame used, not half of it.
        let (half_w, half_h) = (
            BOUNDS.width / 2.0 - GRAPH_PAD,
            BOUNDS.height / 2.0 - GRAPH_PAD,
        );
        let (mut far_x, mut far_y) = (0.0f32, 0.0f32);
        let (yaw, pitch) = (st.yaw, st.pitch);
        for t in 0..=40 {
            st.pitch = -PITCH_LIMIT + 2.0 * PITCH_LIMIT * t as f32 / 40.0;
            for k in 0..360 {
                st.yaw = yaw + k as f32 * std::f32::consts::TAU / 360.0;
                for (x, y) in on_screen(&c, &st) {
                    far_x = far_x.max((x - BOUNDS.width / 2.0).abs());
                    far_y = far_y.max((y - BOUNDS.height / 2.0).abs());
                }
            }
        }
        st.pitch = pitch;
        assert!(
            far_x <= half_w + 0.5 && far_y <= half_h + 0.5,
            "{far_x} {far_y}"
        );
        assert!(
            far_x >= half_w * 0.97 || far_y >= half_h * 0.97,
            "the turn reaches the frame's edge: {far_x} of {half_w}, {far_y} of {half_h}"
        );
        for k in 0..24 {
            st.yaw = k as f32 * 0.27;
            st.pitch = (k as f32 * 0.4).sin() * 1.4;
            for (x, y) in on_screen(&c, &st) {
                assert!(
                    (0.0..=BOUNDS.width).contains(&x) && (0.0..=BOUNDS.height).contains(&y),
                    "({x}, {y}) is out of the frame at yaw {} pitch {}",
                    st.yaw,
                    st.pitch
                );
            }
        }
    }

    /// Dragging the 3D map turns it and nothing more: tilted up and down,
    /// as an orbit tilts it, it is drawn at one scale throughout. The fit
    /// was the farthest a node got in a turn at the tilt of the moment, and
    /// a drag up or down zoomed the graph in and out under the hand.
    #[test]
    fn tilting_the_3d_map_never_zooms_it() {
        let l = layout(40);
        let (mut st, t0, f) = settled(&l, true);
        let c = canvas(&l, true, false);
        let scale = st.fit_scale;
        assert!(scale > 0.0);
        st.drag = Drag::Orbit;
        for (k, frame) in (f..f + 120).enumerate() {
            st.pitch = (k as f32 * 0.05).sin() * 1.4;
            st.yaw += 0.02;
            let now = t0 + std::time::Duration::from_micros(16_667 * frame as u64);
            let _ = c.tick(
                &mut st,
                BOUNDS,
                now,
                iced::advanced::mouse::Cursor::Unavailable,
            );
            assert!(
                (st.fit_scale - scale).abs() / scale < 1e-3,
                "zoomed at pitch {}: {} from {scale}",
                st.pitch,
                st.fit_scale
            );
        }
    }

    /// An orbit let go while moving keeps turning, slowing to a stop: the
    /// camera does not halt dead under a flick, nor run on forever.
    #[test]
    fn a_released_orbit_coasts_to_a_stop() {
        let l = layout(40);
        let (mut st, t0, f) = settled(&l, true);
        let c = canvas(&l, true, false);
        let event = |st: &mut GraphState, e: iced::Event, at: Point| {
            <GraphCanvas<'_> as iced::widget::canvas::Program<Message>>::update(
                &c,
                st,
                &e,
                BOUNDS,
                iced::advanced::mouse::Cursor::Available(at),
            )
        };
        let corner = Point::new(2.0, 2.0);
        let _ = event(
            &mut st,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            corner,
        );
        assert_eq!(st.drag, Drag::Orbit);
        for k in 1..=6 {
            let at = Point::new(2.0 + 12.0 * k as f32, 2.0);
            let _ = event(
                &mut st,
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: at }),
                at,
            );
            let _ = steps(&c, &mut st, t0, f + k, 1);
        }
        let _ = event(
            &mut st,
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
            Point::new(74.0, 2.0),
        );
        let released = st.yaw;
        assert!(st.yaw_vel > 1.0, "flung: {}", st.yaw_vel);
        // The turn, frame by frame: only ever slower.
        let turns: Vec<f32> = (0..300)
            .map(|k| {
                let before = st.yaw;
                let _ = steps(&c, &mut st, t0, f + 7 + k, 1);
                st.yaw - before
            })
            .collect();
        assert!(
            st.yaw > released + 0.1,
            "it coasted on: {} → {}",
            released,
            st.yaw
        );
        assert!(
            turns.windows(2).all(|w| w[1] <= w[0] + 1e-6),
            "only ever slowing: {turns:?}"
        );
        assert!(graph_settled(&st), "and came to rest");
    }

    /// A turn of the map by hand is about the map's own middle, where it
    /// stands — also after a row of the panel sent the camera to a node:
    /// the camera kept that node for its centre, and a drag swung the
    /// whole map round a file at its rim. The camera lets go of the node
    /// as the turn begins, and nothing slides for it. Zoomed in on a node
    /// with the map's middle out of the frame, the turn is about the node:
    /// about a middle out of sight, it swung the node out of sight too.
    #[test]
    fn a_turn_by_hand_is_about_the_maps_middle() {
        let l = star(7);
        let (mut st, t0, mut f) = settled(&l, true);
        let far = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
        let middle = |st: &GraphState| {
            let (x, y, _, _) = GraphCanvas::point_screen(middle_of(&st.pos), st);
            (x, y)
        };
        // The camera sent to the leaf farthest from the map's middle, by a
        // row of its panel (`sent`) — and a map with the same leaf picked,
        // its camera sent nowhere (`unsent`).
        let at_rest = on_screen(&canvas(&l, true, false), &st);
        let leaf = (1..7)
            .max_by(|&a, &b| far(at_rest[a], middle(&st)).total_cmp(&far(at_rest[b], middle(&st))))
            .unwrap();
        let pick = node_pick(&l, crate::Overlay::ProjectImports, leaf).unwrap();
        let shown = |focus_rev: u64| {
            canvas(&l, true, false)
                .with_search("", &[], 0, focus_rev)
                .with_pick(Some(&pick))
                .with_panel(true)
        };
        let (sent, unsent) = (shown(1), shown(0));
        let event = |c: &GraphCanvas<'_>, st: &mut GraphState, e: iced::Event, at: Point| {
            <GraphCanvas<'_> as iced::widget::canvas::Program<Message>>::update(
                c,
                st,
                &e,
                BOUNDS,
                iced::advanced::mouse::Cursor::Available(at),
            )
        };
        let redraw = |c: &GraphCanvas<'_>, st: &mut GraphState, f: usize| {
            let now = t0 + std::time::Duration::from_micros(16_667 * f as u64);
            let _ = event(
                c,
                st,
                iced::Event::Window(iced::window::Event::RedrawRequested(now)),
                Point::new(-10.0, -10.0),
            );
        };
        // A drag from the map's empty corner, then the frames it comes to
        // rest in: where the map's middle and the leaf stood at each.
        let turn = |c: &GraphCanvas<'_>, st: &mut GraphState, f: &mut usize| {
            let corner = Point::new(2.0, 2.0);
            let _ = event(
                c,
                st,
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                corner,
            );
            assert_eq!(st.drag, Drag::Orbit, "a press on the map's empty corner");
            let mut seen = Vec::new();
            for k in 1..=40 {
                let at = Point::new(2.0 + 6.0 * k as f32, 2.0 + 2.0 * k as f32);
                let _ = event(
                    c,
                    st,
                    iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: at }),
                    at,
                );
                *f += 1;
                redraw(c, st, *f);
                seen.push((middle(st), on_screen(c, st)[leaf]));
            }
            let _ = event(
                c,
                st,
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
                Point::new(242.0, 82.0),
            );
            for _ in 0..400 {
                *f += 1;
                redraw(c, st, *f);
            }
            seen
        };
        let rest = |c: &GraphCanvas<'_>, st: &mut GraphState, f: &mut usize| {
            for _ in 0..400 {
                *f += 1;
                redraw(c, st, *f);
            }
        };
        rest(&sent, &mut st, &mut f);
        assert_eq!(st.focus, Some(leaf), "precondition: the camera is on it");
        let (held, leaf_at) = (middle(&st), on_screen(&sent, &st)[leaf]);
        assert!(
            far(held, leaf_at) > 60.0,
            "precondition: the leaf is off the middle: {held:?} {leaf_at:?}"
        );
        let seen = turn(&sent, &mut st, &mut f);
        assert_eq!(st.focus, None, "the camera kept the node");
        // The same turn of the map sent nowhere: the two end as one.
        let (mut plain, _, mut g) = settled(&l, true);
        rest(&unsent, &mut plain, &mut g);
        assert_eq!(
            plain.focus, None,
            "precondition: this camera was sent nowhere"
        );
        let _ = turn(&unsent, &mut plain, &mut g);
        let (ours, theirs) = (on_screen(&sent, &st), on_screen(&unsent, &plain));
        for (i, (a, b)) in ours.iter().zip(&theirs).enumerate() {
            assert!(
                far(*a, *b) < 1.5,
                "node {i} is at {a:?}, and at {b:?} on a map sent nowhere"
            );
        }
        // And it is eased back over the map, not thrown there.
        let home = far(held, seen[0].0).max(far(held, seen.last().unwrap().0));
        let leap = std::iter::once(held)
            .chain(seen.iter().map(|(m, _)| *m))
            .collect::<Vec<_>>()
            .windows(2)
            .map(|w| far(w[0], w[1]))
            .fold(0.0f32, f32::max);
        assert!(
            home > 20.0,
            "precondition: the map had somewhere to go back to"
        );
        assert!(
            leap < home * 0.3,
            "the map leapt {leap} of {home} in a frame"
        );

        // Zoomed in on the leaf, the map's middle out of the frame: the
        // turn is about the leaf, which stays where it is.
        let (mut st, _, mut f) = settled(&l, true);
        redraw(&sent, &mut st, f + 1);
        st.zoom = 5.0;
        st.zoom_target = 5.0;
        rest(&sent, &mut st, &mut f);
        assert_eq!(st.focus, Some(leaf));
        let (x, y) = middle(&st);
        assert!(
            !(0.0..=BOUNDS.width).contains(&x) || !(0.0..=BOUNDS.height).contains(&y),
            "precondition: the middle is out of the frame: {x} {y}"
        );
        let leaf_at = on_screen(&sent, &st)[leaf];
        let seen = turn(&sent, &mut st, &mut f);
        assert_eq!(st.focus, Some(leaf), "the camera let go of what it shows");
        let strayed = seen
            .iter()
            .map(|(_, at)| far(*at, leaf_at))
            .fold(0.0f32, f32::max);
        assert!(strayed < 1.5, "the leaf strayed {strayed} from the middle");
    }

    #[test]
    fn alt_drag_moves_the_map_in_3d() {
        let l = layout(40);
        let (mut st, t0, f) = settled(&l, true);
        let c = canvas(&l, true, false);
        let event = |st: &mut GraphState, e: iced::Event, at: Point| {
            <GraphCanvas<'_> as iced::widget::canvas::Program<Message>>::update(
                &c,
                st,
                &e,
                BOUNDS,
                iced::advanced::mouse::Cursor::Available(at),
            )
        };
        let held = |mods: iced::keyboard::Modifiers| {
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(mods))
        };
        let press =
            || iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left));
        let release = || {
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            ))
        };
        let before = on_screen(&c, &st);
        let (yaw, pitch, world) = (st.yaw, st.pitch, st.pos.clone());

        // Alt held, the press on a node: the map is what the drag moves.
        let on = Point::new(before[7].0, before[7].1);
        let _ = event(&mut st, held(iced::keyboard::Modifiers::ALT), on);
        let _ = event(&mut st, press(), on);
        assert_eq!(st.drag, Drag::Pan);
        let mut at = on;
        for k in 1..=6 {
            at = Point::new(on.x + 10.0 * k as f32, on.y - 5.0 * k as f32);
            let _ = event(
                &mut st,
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: at }),
                at,
            );
            let _ = steps(&c, &mut st, t0, f + k, 1);
            // Under the hand the whole way: no frame of it drifts.
            let here = on_screen(&c, &st);
            let off = here
                .iter()
                .zip(&before)
                .map(|(h, b)| (h.0 - b.0 - 10.0 * k as f32).hypot(h.1 - b.1 + 5.0 * k as f32))
                .fold(0.0f32, f32::max);
            assert!(off < 0.5, "frame {k}: a node is {off} off the hand");
        }
        let said = event(&mut st, release(), at);
        assert!(
            said.is_none_or(|a| a.into_inner().0.is_none()),
            "a drag that moved the map picked a node"
        );
        let _ = steps(&c, &mut st, t0, f + 7, 120);
        let after = on_screen(&c, &st);
        for (i, (b, a)) in before.iter().zip(&after).enumerate() {
            let off = (a.0 - b.0 - 60.0).hypot(a.1 - b.1 + 30.0);
            assert!(off < 0.5, "node {i} is {off} from where the hand left it");
        }
        assert_eq!((st.yaw, st.pitch), (yaw, pitch), "the camera turned");
        assert_eq!(st.pos, world, "a node was pulled out of the graph");
        assert_eq!(st.pan_3d, iced::Vector::new(60.0, -30.0));
        assert_eq!(st.pan, iced::Vector::new(0.0, 0.0), "the flat map moved");
        assert!(graph_settled(&st), "and came to rest");

        // Alt let go, a drag turns the camera again and moves nothing.
        let corner = Point::new(2.0, 2.0);
        let _ = event(&mut st, held(iced::keyboard::Modifiers::empty()), corner);
        let _ = event(&mut st, press(), corner);
        assert_eq!(st.drag, Drag::Orbit);
        let to = Point::new(40.0, 2.0);
        let _ = event(
            &mut st,
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: to }),
            to,
        );
        let _ = event(&mut st, release(), to);
        assert!(st.yaw > yaw + 0.1, "it did not turn: {}", st.yaw);
        assert_eq!(st.pan_3d, iced::Vector::new(60.0, -30.0));
    }

    /// The 3D map's move is the 3D map's: flat, the map is where the flat
    /// one was left, and each comes back as the picture returns to it.
    #[test]
    fn each_mode_keeps_its_own_move() {
        let mut st = GraphState {
            pan: iced::Vector::new(120.0, -40.0),
            pan_3d: iced::Vector::new(-60.0, 25.0),
            ..Default::default()
        };
        st.dim = 1.0;
        assert_eq!(st.moved_by(), iced::Vector::new(-60.0, 25.0));
        st.dim = 0.0;
        assert_eq!(st.moved_by(), iced::Vector::new(120.0, -40.0));
        st.dim = 0.5;
        assert_eq!(st.moved_by(), iced::Vector::new(30.0, -7.5));
        st.unmove();
        assert_eq!(st.moved_by(), iced::Vector::new(0.0, 0.0));
    }

    /// A label whose side of its node a neighbour's label has taken goes to
    /// the other side, when there is room there; it was hidden.
    #[test]
    fn a_crowded_label_takes_the_other_side_of_its_node() {
        // A neighbour's label already right of the node.
        let taken = [label_rect(100.0, 50.0, 5.0, 60.0, false)];
        let (rect, left) =
            label_spot(&[&taken], 100.0, 50.0, 5.0, 60.0, false, Some(800.0)).expect("a place");
        assert!(left, "{rect:?}");
        assert!(rect.x + rect.width <= 100.0 - 5.0);
        // At the frame's left edge there is no other side.
        let near_edge = [label_rect(20.0, 50.0, 5.0, 60.0, false)];
        assert_eq!(
            label_spot(&[&near_edge], 20.0, 50.0, 5.0, 60.0, false, Some(800.0)).map(|s| s.1),
            None
        );
        // Nothing in the way: its own side.
        assert_eq!(
            label_spot(&[], 100.0, 50.0, 5.0, 60.0, false, Some(800.0)).map(|s| s.1),
            Some(false)
        );
    }

    /// A label keeps clear of another node's disc as of its label: one
    /// moved off a neighbour's label was drawn over that neighbour's dot.
    #[test]
    fn a_label_keeps_off_another_nodes_disc() {
        // A node just right of this one: its disc where this label would
        // run.
        let discs = [node_disc(100.0, 50.0, 5.0), node_disc(140.0, 52.0, 5.0)];
        let (rect, left) =
            label_spot(&[&discs], 100.0, 50.0, 5.0, 60.0, false, Some(800.0)).expect("a place");
        assert!(left, "{rect:?}");
        // Its own disc is never in its way.
        assert_eq!(
            label_spot(&[&discs[..1]], 100.0, 50.0, 5.0, 60.0, false, Some(800.0)).map(|s| s.1),
            Some(false)
        );
        // A disc either side: no name at rest (the pointer still shows it).
        let boxed = [
            node_disc(100.0, 50.0, 5.0),
            node_disc(140.0, 52.0, 5.0),
            node_disc(60.0, 48.0, 5.0),
        ];
        assert_eq!(
            label_spot(&[&boxed], 100.0, 50.0, 5.0, 60.0, false, Some(800.0)),
            None
        );
    }

    /// On a map that turns, a label keeps its side: with its own side
    /// taken it has no place, where a flat map gives it the other. Given
    /// the other, a name crossed its node and back with every neighbour
    /// that passed as the map turned.
    #[test]
    fn a_label_keeps_its_side_on_a_turning_map() {
        let taken = [label_rect(100.0, 50.0, 5.0, 60.0, false)];
        let flat = label_spot(&[&taken], 100.0, 50.0, 5.0, 60.0, false, Some(800.0));
        assert_eq!(flat.map(|s| s.1), Some(true), "a flat map: across");
        let turning = label_spot(&[&taken], 100.0, 50.0, 5.0, 60.0, false, None);
        assert_eq!(turning, None, "a turning map: it waits");
        // Free, it is on its side either way.
        let free = label_spot(&[], 100.0, 50.0, 5.0, 60.0, true, None);
        assert_eq!(free.map(|s| s.1), Some(true));
        // And as the map turns for a while, no name goes to its node's
        // left: nothing here is near the frame's right edge.
        let l = star(24);
        let c = canvas(&l, true, true);
        let mut st = GraphState::default();
        let start = std::time::Instant::now();
        let cursor = iced::advanced::mouse::Cursor::Unavailable;
        for f in 0..240 {
            let now = start + std::time::Duration::from_micros(16_667 * f);
            let _ = c.tick(&mut st, BOUNDS, now, cursor);
            let proj = c.project_all(BOUNDS, &st);
            for (i, side) in st.label_side_target.iter().enumerate() {
                let (x, _, _, persp) = proj[i];
                let r = node_radius(l.nodes[i].weight, persp);
                let past = x + r + 3.0 + st.label_w[i] - (BOUNDS.width - 2.0);
                assert!(
                    *side < 0.5 || past > -LABEL_SIDE_SLACK,
                    "frame {f}: node {i} named on its left with room on its right"
                );
            }
        }
    }

    /// A label coming in never fades in over one going out: it waits until
    /// that one has gone, and that one goes quickly. Cross-fading over each
    /// other, in a small map that turns, the two read as neither.
    #[test]
    fn a_label_fades_in_only_once_the_one_in_its_place_has_gone() {
        let l = layout(40);
        let c = canvas(&l, true, true);
        let mut st = GraphState::default();
        let small = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 480.0,
            height: 360.0,
        };
        let t0 = std::time::Instant::now();
        let n = l.nodes.len();
        let mut crossings = 0;
        for f in 0..1200u64 {
            let before = st.label_alpha.clone();
            let _ = c.tick(
                &mut st,
                small,
                t0 + std::time::Duration::from_micros(16_667 * f),
                iced::advanced::mouse::Cursor::Unavailable,
            );
            if f < 30 {
                continue;
            }
            let at: Vec<_> = (0..n).map(|i| c.node_screen(i, small, &st)).collect();
            let rect = |i: usize| {
                let (x, y, _, persp) = at[i];
                let r = node_radius(l.nodes[i].weight, persp);
                label_rect(x, y, r, st.label_w[i], st.label_side[i] >= 0.5)
            };
            for i in 0..n {
                let a = st.label_alpha[i];
                let rising = a > before.get(i).copied().unwrap_or(0.0) + 1e-4;
                if !rising || !(0.1..0.5).contains(&a) {
                    continue;
                }
                for j in (0..n).filter(|&j| j != i) {
                    let going = st.label_target[j] <= 0.0 && st.label_alpha[j] > 0.1;
                    if going && rects_overlap(rect(i), rect(j)) {
                        crossings += 1;
                    }
                }
            }
        }
        assert_eq!(crossings, 0, "labels faded in over ones going out");
    }

    /// In a settled map, no label shown in full lies over another node's
    /// disc: the pass that places them keeps clear of every disc, not only
    /// of the labels before.
    #[test]
    fn a_settled_maps_labels_keep_off_other_nodes_discs() {
        let l = layout(40);
        let (st, _, _) = settled(&l, false);
        let c = canvas(&l, false, false);
        let at: Vec<(f32, f32, f32, f32)> = (0..l.nodes.len())
            .map(|i| c.node_screen(i, BOUNDS, &st))
            .collect();
        let disc = |j: usize| {
            let (x, y, _, persp) = at[j];
            node_disc(x, y, node_radius(l.nodes[j].weight, persp))
        };
        let mut shown = 0;
        for (i, &(x, y, _, persp)) in at.iter().enumerate() {
            if st.label_target[i] < 0.6 {
                continue;
            }
            shown += 1;
            let r = node_radius(l.nodes[i].weight, persp);
            let rect = label_rect(x, y, r, st.label_w[i], st.label_side_target[i] >= 0.5);
            for j in (0..l.nodes.len()).filter(|&j| j != i) {
                assert!(
                    !rects_overlap(rect, disc(j)),
                    "{}'s label over {}'s dot",
                    l.nodes[i].label,
                    l.nodes[j].label
                );
            }
        }
        assert!(shown > 10, "a map named at all: {shown}");
    }

    /// A label that would run off the right edge is drawn left of its node,
    /// and one moving between the sides is eased across, not flipped.
    #[test]
    fn a_label_at_the_right_edge_sits_left_of_its_node() {
        let l = layout(40);
        let (mut st, t0, f) = settled(&l, false);
        let c = canvas(&l, false, false);
        let shown = on_screen(&c, &st);
        let right = (0..shown.len())
            .max_by(|&a, &b| shown[a].0.total_cmp(&shown[b].0))
            .unwrap();
        assert_eq!(st.label_side[right], 0.0, "room enough on the right");
        // Panned to the edge: its label goes over to the left, eased.
        st.pan.x = BOUNDS.width - shown[right].0 - 20.0;
        st.touch();
        let _ = steps(&c, &mut st, t0, f, 1);
        assert_eq!(st.label_side_target[right], 1.0);
        let side = st.label_side[right];
        assert!(side > 0.0 && side < 1.0, "eased: {side}");
        let _ = steps(&c, &mut st, t0, f + 1, 120);
        assert_eq!(st.label_side[right], 1.0);
    }
}
