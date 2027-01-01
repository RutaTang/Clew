//! All view code: toolbar, sidebar (files / search / marks), split code
//! panes, outline, status bar and the finder modal (files / symbols / :N).

use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::text::Wrapping;
use iced::widget::{
    Column, Row, center, column, container, mouse_area, opaque, row, scrollable, slider, space,
    stack, text, text_input, tooltip,
};
use iced::{Element, Fill, Length, Padding, Task};

use crate::app::model::Question;
use crate::codeview::CodeView;
use crate::finder::FinderMode;
use crate::fs_scan::DirNode;
use crate::glyph::{self, Glyph, WindowGlyph};
use crate::viewer::Viewer;
use crate::{App, Message, SidebarTab, TimeScope, TimeTravel, theme};
use crate::{
    AskMsg, CallsMsg, ConnectMsg, ContentMsg, DebugMsg, DocsMsg, EditorMsg, ExplainMsg,
    GlossaryMsg, GraphMsg, HistoryMsg, HoverMsg, LspMsg, NavMsg, OverviewMsg, ProjectMsg,
    ReadingMsg, SemanticMsg, SettingsMsg, SyncMsg, TimeTravelMsg, TutorialMsg, UpdaterMsg, WalkMsg,
    WindowMsg,
};
use crate::{tr, tr_noop, trn};
mod anchored;
// A line of text on the design's baseline wherever it lands (`ts::set_in`).
mod baseline;
mod clipped;
// The blocks of a page, where they are in the view.
mod foldmark;
mod spots;
pub(crate) use spots::{OVER, Scroll, scroll_page, scroll_page_to};
mod mathflow;
mod mathtext;
// A canvas drawn as layers: a tip over a diagram covers its words.
mod corner_safe;
mod drawing;
mod dropdown;
mod escape_clears;
mod layered;
mod magnified;
pub(crate) mod picker;
mod right_press;
pub(crate) use right_press::{MenuBackdrop, RightPress};
mod ring;
pub(crate) mod terminal;
mod tree_keys;
pub(crate) use anchored::*;
mod chrome;
pub(crate) use chrome::*;
mod ops;
pub(crate) use ops::*;
pub(crate) use ring::RingAsk;
mod diagram;
mod dialogs;
pub(crate) use diagram::arranged as arranged_diagram;
pub(crate) use dialogs::*;
mod fakerun;
pub(crate) mod jump;
mod press;
mod runconfig;
pub(crate) use press::{Press, button};
mod proof;
mod weakspots;
pub(crate) use fakerun::*;
pub(crate) use weakspots::{of_a_document, only_notes, reason_words, spot_name};
mod seen;
mod slide;
mod tutorial;
pub(crate) use tutorial::*;
mod statusbar;
// Text that changes while it is watched, in a slot that does not.
pub(crate) mod steady;
// Tooltips that wait for the pointer to rest.
pub(crate) mod tip;
pub(crate) use statusbar::*;
mod panes;
pub(crate) use panes::*;
mod fresh;
// What a wait says of itself, only once it has lasted.
mod late;
// A height held while what is under it is asked about.
mod held;
// The margin's notes, each level with its function.
mod note_stack;
pub(crate) mod placed;
mod reader_scroll;
pub(crate) use reader_scroll::*;
mod data;
mod datatable;
mod datatree;
mod docs_stats;
mod document;
pub(crate) use data::{data_on_screen, table_on_screen};
pub(crate) use schema::card_beside;
// A picture that plays, where it is a GIF.
mod face;
mod film;
mod glossary;
pub(crate) use glossary::glossary_home;
#[cfg(test)]
pub(crate) use glossary::time_to_set as glossary_time_to_set;
mod file_icon;
pub(crate) use docs_stats::*;
pub(crate) mod pagesearch;
mod panels;
pub(crate) use panels::*;
mod sidebar;
pub(crate) use sidebar::*;
pub(crate) use sidebar::{TREE_ROW_GAP, TREE_ROW_H, tree_row_index};
mod toolbar;
pub(crate) use toolbar::*;
mod sheet;
pub(crate) use sheet::*;
mod explain_view;
pub(crate) use explain_view::*;
mod connect;
mod crumbless;
pub(crate) use connect::*;
mod graph;
pub(crate) use graph::*;
mod archview;
mod bars;
// What a plugin's page is made of beside rows: charts, dense tables, and
// panels side by side.
mod board;
mod figure;
mod grid;
mod headline;
pub(crate) use grid::{Sort as TableSort, begins_down, given as given_order, order as table_order};
mod plot;
mod pluginboard;
mod profile;
mod tiles;
// The architecture page: a level of the project at a time.
mod archpage;
pub(crate) use archpage::{arch_home, arch_shown_zoom, road_home, road_shown_zoom};
// A walkthrough drawn as the graph it is.
mod walkgraph;
pub(crate) use archview::{
    MAX_ZOOM as ARCH_MAX_ZOOM, MIN_ZOOM as ARCH_MIN_ZOOM, zoom_step as arch_zoom_step,
};
mod graph_labels;
mod history;
mod memo;
mod schema;
pub use memo::ViewMemo;
pub(crate) use memo::{
    CallsSummary, DocsGroup, DocsKey, ImportRanks, ImportsFound, ImportsOf, MapListed, RankedFile,
    Same,
};
mod media;
mod notebook;
pub(crate) use notebook::*;
mod outline;
mod overlays;
pub(crate) mod problems;
pub(crate) use overlays::*;
mod plugins;
pub(crate) use plugins::*;
mod updater;
mod usage;
pub(crate) use updater::*;
mod askfloat;
mod form;
pub(crate) mod heard;
mod meter;
mod setup;
pub(crate) use askfloat::*;
mod voice;
pub(crate) use voice::*;
#[cfg(test)]
pub(crate) mod tests;

/// Text sizes by typographic role: the `theme::ui_size` table under short
/// names, so a view reads `.size(ts::SMALL)` and the scale lives in one place.
pub(crate) mod ts {
    use crate::theme::{TextRole, ui_size};

    pub(crate) const CAPTION: f32 = ui_size(TextRole::Caption);
    pub(crate) const SMALL: f32 = ui_size(TextRole::Small);
    pub(crate) const BODY: f32 = ui_size(TextRole::Body);
    pub(crate) const BASE: f32 = ui_size(TextRole::Base);
    pub(crate) const READING: f32 = ui_size(TextRole::Reading);
    pub(crate) const EMPHASIS: f32 = ui_size(TextRole::Emphasis);
    pub(crate) const SUBTITLE: f32 = ui_size(TextRole::Subtitle);
    pub(crate) const TITLE: f32 = ui_size(TextRole::Title);
    pub(crate) const HEADING: f32 = ui_size(TextRole::Heading);
    pub(crate) const DISPLAY: f32 = ui_size(TextRole::Display);
    pub(crate) const HERO: f32 = ui_size(TextRole::Hero);
    /// A face's ascent and descent, and how high its capitals and figures
    /// stand, in em.
    #[derive(Clone, Copy)]
    pub(crate) struct Face {
        ascent: f32,
        descent: f32,
        cap: f32,
    }

    /// Inter, the interface's face (1984 and 494 of 2048 units, its
    /// capitals 1490).
    pub(crate) const INTER: Face = Face {
        ascent: 0.968_75,
        descent: 0.241_211,
        cap: 0.727_539,
    };
    /// JetBrains Mono, the code's (1020 and 300 of 1000, its capitals 730).
    pub(crate) const MONO: Face = Face {
        ascent: 1.02,
        descent: 0.3,
        cap: 0.73,
    };

    impl Face {
        /// Its ascent and descent at `size`, each rounded to a whole
        /// pixel, as the design's renderer takes them (at every scale).
        pub(crate) fn rounded(self, size: f32) -> (f32, f32) {
            ((self.ascent * size).round(), (self.descent * size).round())
        }

        /// Its `line-height: normal` at `size`: the two rounded together.
        pub(crate) fn normal(self, size: f32) -> f32 {
            let (ascent, descent) = self.rounded(size);
            ascent + descent
        }
    }

    /// The design's `line-height: normal` for Inter at `size`: the face's
    /// rounded ascent and descent (see [`Face`]). For text stacked in a box
    /// its lines size: iced's default of 1.3 sets each such line a pixel
    /// or so off the design.
    pub(crate) fn normal_line(size: f32) -> iced::widget::text::LineHeight {
        normal_of(INTER, size)
    }

    /// [`normal_line`] for JetBrains Mono.
    pub(crate) fn normal_line_code(size: f32) -> iced::widget::text::LineHeight {
        normal_of(MONO, size)
    }

    fn normal_of(face: Face, size: f32) -> iced::widget::text::LineHeight {
        iced::widget::text::LineHeight::Absolute(face.normal(size).into())
    }

    /// How tall a line of Inter at `size` is that stands level with a mark
    /// beside it: the whole number of pixels nearest iced's 1.3 that
    /// leaves as many over the face's rounded ascent and descent as under
    /// them. The text engine puts what a line has to spare over its text
    /// only in whole pixels, and the rest under it: in a line of 1.3 —
    /// 14.95 px for text of 11.5 — the figures stood two thirds of a pixel
    /// over the line's middle, and a mark centred beside a count, or the
    /// arrows either side of "2/5", hung low by as much. In a line this
    /// tall their middle is the line's, to a part of a pixel
    /// ([`Face::figures_middle`]), and its top and baseline are whole
    /// pixels where the line's box is.
    pub(crate) fn level(size: f32) -> f32 {
        INTER.level(size)
    }

    /// [`level`], as a text's line height.
    pub(crate) fn level_line(size: f32) -> iced::widget::text::LineHeight {
        iced::widget::text::LineHeight::Absolute(level(size).into())
    }

    impl Face {
        /// [`level`] for this face.
        pub(crate) fn level(self, size: f32) -> f32 {
            let normal = self.normal(size);
            normal + 2.0 * ((1.3 * size - normal) / 2.0).round().max(0.0)
        }

        /// How far under the top of a line `line` tall the middle of its
        /// capitals and figures is, at `size`: half their height over its
        /// baseline, which the text engine sets the face's rounded ascent
        /// under what whole pixels the line has to spare over its text.
        /// Where a mark's middle goes, to stand level with them.
        pub(crate) fn figures_middle(self, size: f32, line: f32) -> f32 {
            let (ascent, descent) = self.rounded(size);
            ((line - (ascent + descent)) / 2.0).floor() + ascent - self.cap * size / 2.0
        }
    }

    /// Where to draw a line of `face` at `size`, laid out
    /// [`Face::normal`] tall (its baseline then its rounded ascent down, as
    /// the vendored text engine sets a line), for its text to sit where
    /// the design's renderer paints it in a line `line` tall from `top`: a
    /// `normal` box centred in the line, its baseline that box's rounded
    /// ascent down, then snapped to a whole pixel.
    pub(crate) fn baseline_top(top: f32, line: f32, face: Face, size: f32) -> f32 {
        let (ascent, descent) = face.rounded(size);
        (top + (line - (ascent + descent)) / 2.0 + ascent).round() - ascent
    }

    /// Where to draw a line of `face` at `size`, laid out
    /// [`Face::normal`] tall, whose own line box is `own` tall (the
    /// design's `line-height`) and centred in a box `height` tall from
    /// `top`: the design's renderer puts that line box on a whole pixel,
    /// and the text in it a whole number of pixels down, the leading over
    /// it floored. With a `normal` line box, as [`baseline_top`].
    pub(crate) fn line_top(top: f32, height: f32, own: f32, face: Face, size: f32) -> f32 {
        (top + (height - own) / 2.0).round() + ((own - face.normal(size)) / 2.0).floor()
    }

    /// `content`, a line of `face` at `size`, set in a box `height` tall as
    /// the design centres a line in one (a button, a row of the chrome, a
    /// menu's): its baseline where the design's renderer paints it, by
    /// [`baseline_top`], wherever the box lands (`ui::baseline`). Left to
    /// centre itself, a text widget lands up to a pixel higher.
    pub(crate) fn set_in<'a, M: 'a>(
        content: iced::widget::Text<'a>,
        height: f32,
        face: Face,
        size: f32,
    ) -> iced::Element<'a, M> {
        set_in_line(content, height, face.normal(size), face, size)
    }

    /// [`set_in`], for a line the design gives a `line-height` of its own:
    /// its line box `own` tall ([`line_top`]).
    pub(crate) fn set_in_line<'a, M: 'a>(
        content: iced::widget::Text<'a>,
        height: f32,
        own: f32,
        face: Face,
        size: f32,
    ) -> iced::Element<'a, M> {
        let line = iced::widget::text::LineHeight::Absolute(face.normal(size).into());
        let laid = iced::widget::container(content.size(size).line_height(line))
            .height(iced::Length::Fixed(height))
            .padding(iced::Padding {
                top: line_top(0.0, height, own, face, size),
                ..iced::Padding::ZERO
            });
        super::baseline::Snapped::new(laid.into(), height, own, face, size).into()
    }

    /// The room a browser leaves either side of what is typed into an
    /// input — its own padding, which the design's inputs keep.
    pub(crate) const FIELD_INSET: f32 = 2.0;

    /// `field`, one line of the interface's face at `size` (`face`'s
    /// metrics), set in a box `height` tall as the design's renderer sets an
    /// input in one: what is typed [`FIELD_INSET`] in from either side, in
    /// the face's own spacing (`fonts::in_control`), its baseline as
    /// [`set_in`]'s.
    pub(crate) fn field_in<'a, M: Clone + 'a>(
        field: iced::widget::TextInput<'a, M>,
        height: f32,
        face: Face,
        size: f32,
    ) -> iced::Element<'a, M> {
        let line = iced::widget::text::LineHeight::Absolute(face.normal(size).into());
        let laid = iced::widget::container(
            field
                .font(crate::fonts::in_control(crate::fonts::UI))
                .size(size)
                .line_height(line)
                .padding(0),
        )
        .height(iced::Length::Fixed(height))
        .padding(iced::Padding {
            top: baseline_top(0.0, height, face, size),
            right: FIELD_INSET,
            bottom: 0.0,
            left: FIELD_INSET,
        });
        super::baseline::Snapped::new(laid.into(), height, face.normal(size), face, size).into()
    }
}

pub fn code_scroll_id(pane: usize) -> iced::widget::Id {
    iced::widget::Id::new(if pane == 0 {
        "code-view-0"
    } else {
        "code-view-1"
    })
}

/// A pane's file, read as its page.
pub fn doc_scroll_id(pane: usize) -> iced::widget::Id {
    iced::widget::Id::new(if pane == 0 {
        "page-view-0"
    } else {
        "page-view-1"
    })
}

pub fn finder_input_id() -> iced::widget::Id {
    iced::widget::Id::new("finder-input")
}

/// What scrolls on the page over the code, whichever page it is: scrolled
/// by a command, said or run by the agent ([`WindowMsg::ScrollPage`]).
pub fn page_scroll_id() -> iced::widget::Id {
    iced::widget::Id::new("page-scroll")
}

/// The Glossary page's list, found again where it was left and begun at
/// its top by a search.
pub fn glossary_scroll_id() -> iced::widget::Id {
    iced::widget::Id::new("glossary-list")
}

/// The Files view's tree, scrolled to the file being read.
pub fn files_tree_id() -> iced::widget::Id {
    iced::widget::Id::new("files-tree")
}

/// The finder's result list, so the selection can be scrolled into view.
pub fn finder_list_id() -> iced::widget::Id {
    iced::widget::Id::new("finder-list")
}

/// The map's search field (see `graph::graph_search_field`).
pub fn graph_search_id() -> iced::widget::Id {
    iced::widget::Id::new("graph-search")
}

pub fn search_input_id() -> iced::widget::Id {
    iced::widget::Id::new("search-input")
}

pub fn find_input_id() -> iced::widget::Id {
    iced::widget::Id::new("find-input")
}

/// The Language model page's API key field: where `SettingsMsg::NeedKey`
/// puts the keyboard.
pub fn settings_key_id() -> iced::widget::Id {
    iced::widget::Id::new("settings-key")
}

/// The Language model page's model and base URL fields: where a failure
/// about them puts the keyboard (`SettingsMsg::Fix`).
pub fn settings_model_id() -> iced::widget::Id {
    iced::widget::Id::new("settings-model")
}

pub fn settings_base_url_id() -> iced::widget::Id {
    iced::widget::Id::new("settings-base-url")
}

pub fn ask_input_id() -> iced::widget::Id {
    iced::widget::Id::new("ask-input")
}

/// The Files view's filter field.
/// The Files view's tree as one stop for the keyboard (`tree_keys`).
pub fn files_tree_keys_id() -> iced::widget::Id {
    iced::widget::Id::new("files-tree-keys")
}

pub fn file_filter_id() -> iced::widget::Id {
    iced::widget::Id::new("file-filter")
}

/// The Notes view's search.
pub fn notes_search_id() -> iced::widget::Id {
    iced::widget::Id::new("notes-search")
}

/// The History view's search.
pub fn history_search_id() -> iced::widget::Id {
    iced::widget::Id::new("history-search")
}

/// The search of a plugin's view in the sidebar.
pub fn side_search_id() -> iced::widget::Id {
    iced::widget::Id::new("plugin-side-search")
}

/// The Reading trail's search.
pub fn trail_search_id() -> iced::widget::Id {
    iced::widget::Id::new("trail-search")
}

/// The Value Flow view's search.
pub fn flow_search_id() -> iced::widget::Id {
    iced::widget::Id::new("flow-search")
}

/// The Progress view's search.
pub fn progress_search_id() -> iced::widget::Id {
    iced::widget::Id::new("progress-search")
}

/// The Outline view's search.
pub fn outline_search_id() -> iced::widget::Id {
    iced::widget::Id::new("outline-search")
}

/// The Outline view's list, so it is kept where the reader is.
pub fn outline_list_id() -> iced::widget::Id {
    iced::widget::Id::new("outline-parts")
}

/// The Progress view's list of the project.
pub fn progress_list_id() -> iced::widget::Id {
    iced::widget::Id::new("progress-list")
}

/// The Problems view's search, and its list.
pub fn problems_search_id() -> iced::widget::Id {
    iced::widget::Id::new("problems-search")
}

pub fn problems_list_id() -> iced::widget::Id {
    iced::widget::Id::new("problems-list")
}

/// The search field of Ask's menu of sessions, focused as the menu opens.
pub fn ask_sessions_search_id() -> iced::widget::Id {
    iced::widget::Id::new("ask-sessions-search")
}

/// The Ask conversation scrollable, so a new answer can snap it to the bottom.
pub fn ask_scroll_id() -> iced::widget::Id {
    iced::widget::Id::new("ask-conversation")
}

/// The Reading trail's list, so it opens on the place being read.
pub fn trail_scroll_id() -> iced::widget::Id {
    iced::widget::Id::new("trail-list")
}

/// The Value Flow view's list, so what a search of it finds is read from
/// its top.
/// The diff's own scroller: what the reading keys scroll while it stands
/// in the code's place.
pub fn diff_scroll_id() -> iced::widget::Id {
    iced::widget::Id::new("diff-view")
}

pub fn flow_scroll_id() -> iced::widget::Id {
    iced::widget::Id::new("flow-list")
}

/// The outline scrollable, so it can follow the caret's current symbol.
pub fn outline_scroll_id() -> iced::widget::Id {
    iced::widget::Id::new("outline-list")
}

/// What the margin's raised note says: what scrolls where it is longer than
/// the margin.
pub fn note_said_id() -> iced::widget::Id {
    iced::widget::Id::new("note-said")
}

/// The Settings page's scroll: each page opens at its top.
pub fn settings_scroll_id() -> iced::widget::Id {
    iced::widget::Id::new("settings-page")
}

pub fn bp_condition_input_id() -> iced::widget::Id {
    iced::widget::Id::new("bp-condition-input")
}

pub fn note_input_id() -> iced::widget::Id {
    iced::widget::Id::new("note-input")
}

/// A field of the sheet setting what a run is given.
pub fn run_edit_input_id(field: crate::app::runchoice::RunField) -> iced::widget::Id {
    use crate::app::runchoice::RunField;
    iced::widget::Id::new(match field {
        RunField::Name => "run-edit-name",
        RunField::Args => "run-edit-args",
        RunField::Cwd => "run-edit-cwd",
        RunField::Env => "run-edit-env",
    })
}

/// The panel of whichever modal is open (every modal is built by
/// [`modal`]), so Tab can keep focus inside it.
pub fn modal_scope_id() -> iced::widget::Id {
    iced::widget::Id::new("modal-scope")
}

/// The one overlay drawn over the app. [`active_overlay`] picks it — the first
/// variant that applies wins, so the order is the stacking priority — and both
/// [`view`] (to draw it) and [`escape_message`] (to dismiss it) go through that
/// choice, so Escape always closes exactly what is on top.
pub(crate) enum ActiveOverlay<'a> {
    Consent(&'a std::path::Path),
    /// The question on screen, its number, and how many more wait behind it.
    LspCommand(&'a crate::PendingLspCommand, u64, usize),
    /// The question on screen, its number, and how many more wait behind it.
    LspConsent(&'a crate::LspConsent, u64, usize),
    /// Whether to install a plugin: the question on screen, its number, and
    /// how many more wait behind it.
    PluginInstall(&'a crate::app::plugins::PendingInstall, u64, usize),
    /// Asked before it is done: a web address a plugin's page links to, a
    /// Remove in Settings → Plugins (over Settings).
    PluginConfirm(&'a crate::app::plugins::Confirm),
    /// "Set Up Project", or Explain All asking first (a first open's
    /// sheet is `Consent`).
    Setup(&'a crate::app::setup::ProjectSetup),
    UpdateNotes,
    Settings,
    Connect,
    /// The sheet before the tour (under Settings, which its steps open).
    TourPrep(&'a crate::app::tutorial::TourPrep),
    BpCondition(&'a (std::path::PathBuf, usize, String)),
    /// Fake run's inputs sheet.
    FakeRun(&'a crate::app::fakerun::Sheet),
    /// The line of text a plugin's command asks for.
    PluginPrompt(&'a crate::app::plugins::Prompt),
    LineNote(&'a (String, usize, String)),
    ReadingNote(&'a (String, String, String)),
    Why(&'a crate::BlameWhy),
    Insight(&'a crate::Insight),
    ToolsMenu,
    /// The strip's Run menu (Run, Debug, Fake Run, Fake Debug).
    RunMenu,
    /// What there is to run, from Run or Debug.
    RunChooser(&'a crate::app::runchoice::RunChooser),
    /// The sheet setting what a run is given.
    RunConfig(&'a crate::app::runchoice::RunEdit),
    TargetMenu,
    AppMenu,
    ViewMenu,
    /// The sidebar's More views menu.
    ViewsMenu,
    Graph(crate::Overlay),
    Finder,
    ContextMenu(&'a crate::ContextMenu),
    TreeMenu(&'a crate::app::state::TreeMenu),
    DataMenu(&'a crate::app::data::DataMenu),
    PageMenu(&'a crate::app::documents::sync::PageMenu),
    Hover(&'a crate::HoverState),
}

/// Where the panes are in the window: between the sidebar and the margin,
/// under the sheet's header, over the bottom panel.
pub(crate) fn panes_rect(app: &App) -> Option<iced::Rectangle> {
    tutorial::region_rect(app, crate::app::tutorial::Anchor::Main)
}

/// Where the lines of `pane`'s code are in the window: of the panes, what
/// its tab (in a split), the find bar and the room over its first line
/// leave.
pub(crate) fn code_rect(app: &App, pane: usize) -> Option<iced::Rectangle> {
    let all = panes_rect(app)?;
    let left = if pane == 1 && app.proj.split {
        panes::pane_width(app) + 1.0
    } else {
        0.0
    };
    // The sheet's own edge, a point round what is on it.
    let edge = 1.0;
    let over = edge + panes::over_the_code(app, pane);
    Some(iced::Rectangle {
        x: sheet::sheet_content_left(app) + left,
        y: all.y + over,
        width: panes::pane_width(app),
        height: (all.height - over - edge).max(0.0),
    })
}

/// The overlay on top right now, if any (see [`ActiveOverlay`]).
pub(crate) fn active_overlay(app: &App) -> Option<ActiveOverlay<'_>> {
    use ActiveOverlay as O;
    // Settings opened from the project's sheet — its "Add an API Key…" —
    // comes up over it, and closes back to it: under the sheet, the click
    // seemed to do nothing.
    let sheet_up = !app.settings.open;
    let overlay = if let Some(root) = app.pending_consent.as_ref().filter(|_| sheet_up) {
        O::Consent(root)
    } else if let Some((number, pending)) = app.proj.pending_lsp_command.on_screen() {
        O::LspCommand(
            pending,
            number,
            app.proj.pending_lsp_command.len() - 1 + app.proj.pending_lsp_consent.len(),
        )
    } else if let Some((number, consent)) = app.proj.pending_lsp_consent.on_screen() {
        O::LspConsent(consent, number, app.proj.pending_lsp_consent.len() - 1)
    } else if let Some((number, pending)) = app.plugins.install.on_screen() {
        O::PluginInstall(pending, number, app.plugins.install.len() - 1)
    } else if let Some(confirm) = &app.plugins.confirm {
        O::PluginConfirm(confirm)
    } else if let Some(setup) = app
        .setup
        .as_ref()
        .filter(|s| sheet_up && s.mode != crate::app::setup::SetupMode::Open)
    {
        O::Setup(setup)
    } else if app.update.show_notes {
        O::UpdateNotes
    } else if app.settings.open {
        O::Settings
    } else if app.connect.is_some() {
        O::Connect
    } else if let Some(prep) = &app.tour_prep {
        O::TourPrep(prep)
    } else if let Some(edit) = &app.proj.bp_cond_edit {
        O::BpCondition(edit)
    } else if let Some(edit) = &app.proj.run_edit {
        O::RunConfig(edit)
    } else if let Some(sheet) = &app.proj.fake.sheet {
        O::FakeRun(sheet)
    } else if let Some(prompt) = &app.plugins.prompt {
        O::PluginPrompt(prompt)
    } else if let Some(edit) = &app.proj.note_edit {
        O::LineNote(edit)
    } else if let Some(edit) = &app.proj.reading_note_edit {
        O::ReadingNote(edit)
    } else if let Some(bw) = &app.proj.blame_why {
        O::Why(bw)
    } else if let Some(insight) = &app.proj.insight {
        O::Insight(insight)
    } else if app.show_tools_menu && !tools_on_strip(app) {
        O::ToolsMenu
    } else if app.show_run_menu && !runs_on_strip(app) {
        O::RunMenu
    } else if let Some(chooser) = &app.proj.run_chooser {
        O::RunChooser(chooser)
    } else if app.show_target_menu {
        O::TargetMenu
    } else if app.show_app_menu {
        O::AppMenu
    } else if app.show_view_menu {
        O::ViewMenu
    } else if app.show_views_menu {
        O::ViewsMenu
    } else if let Some(overlay) = app.proj.overlay {
        O::Graph(overlay)
    } else if app.proj.finder.open {
        O::Finder
    } else if let Some(menu) = &app.proj.context_menu {
        O::ContextMenu(menu)
    } else if let Some(menu) = &app.proj.tree_menu {
        O::TreeMenu(menu)
    } else if let Some(menu) = &app.proj.data_menu {
        O::DataMenu(menu)
    } else if let Some(menu) = &app.proj.sync.menu {
        O::PageMenu(menu)
    } else if let Some(hover) = app
        .proj
        .hover
        .as_ref()
        // Over the code it is of, and not over a page that covers the
        // panes (Statistics, a doc page): open when one came, it stayed.
        .filter(|h| h.says_something() && pane_cover(app).is_none())
    {
        O::Hover(hover)
    } else {
        return None;
    };
    Some(overlay)
}

/// What every question waiting on the user offers ([`App::questions_waiting`]),
/// drawn or not: the project's sheet under Settings, the connect sheet
/// under another, an approval card in an Ask put away — its answers on
/// every page. What is said for them while they are out of reach is held
/// (`App::said_to_question`): sent on to Ask, a "yes" would read to the
/// agent asking as consent, and a "no" would wait there on the question.
pub(crate) fn answers_waiting(app: &App) -> Vec<heard::Target> {
    heard::gather_of(|| {
        let mut parts: Vec<Element<'_, Message>> = Vec::new();
        for question in app.questions_waiting() {
            match question {
                Question::Project(_) => {
                    if let Some(root) = app.pending_consent.as_deref() {
                        parts.push(consent_sheet(app, root, false));
                    }
                }
                Question::LspCommand(_) => {
                    if let Some((number, pending)) = app.proj.pending_lsp_command.on_screen() {
                        parts.push(lsp_command_modal(pending, number, 0, false));
                    }
                }
                Question::LspConsent(_) => {
                    if let Some((number, consent)) = app.proj.pending_lsp_consent.on_screen() {
                        parts.push(lsp_consent_modal(consent, number, 0, false));
                    }
                }
                Question::Plugin(_) => {
                    if let Some((number, pending)) = app.plugins.install.on_screen() {
                        parts.push(plugin_install_modal(
                            pending,
                            number,
                            0,
                            false,
                            &app.install_keys(pending),
                            app.window_height,
                        ));
                    }
                }
                Question::TrustHost(_) | Question::ForgetHostKey(_) => {
                    parts.push(connect_modal(app));
                }
                Question::Approval { .. } => {
                    if let Some((turn, approval)) = app.first_approval() {
                        let (_, pages) = panels::shown_answers(&approval.options, 0);
                        for page in 0..pages {
                            parts.push(panels::approval_card(
                                turn.stream,
                                approval,
                                false,
                                f32::INFINITY,
                                page,
                            ));
                        }
                    }
                }
            }
        }
        parts
    })
}

/// The sheet a first open asks on, about the folder at `root`: with the
/// look at the project it shows, once that is under way.
fn consent_sheet<'a>(
    app: &'a App,
    root: &'a std::path::Path,
    asked: impl Into<crate::ui::placed::Asked>,
) -> Element<'a, Message> {
    let setup = app
        .setup
        .as_ref()
        .filter(|s| s.root == root && s.mode == crate::app::setup::SetupMode::Open);
    setup::setup_sheet(app, root, setup, asked)
}

impl<'a> ActiveOverlay<'a> {
    /// Which overlay it is, when it holds the keys yet takes none to a
    /// field of its own: every one but the hover peek (no keys), the
    /// finder and the note and condition editors (each focuses its input).
    /// Opened, it leaves the keyboard where it was — in a field under it
    /// (Ask, Search, Find), whose Enter would act behind it — unless that
    /// is taken away (`App::update`).
    pub(crate) fn leaves_focus(&self) -> Option<&'static str> {
        Some(match self {
            Self::Consent(_) => "consent",
            Self::LspCommand(..) => "lsp-command",
            Self::LspConsent(..) => "lsp-consent",
            Self::PluginInstall(..) => "plugin-install",
            Self::PluginConfirm(_) => "plugin-confirm",
            Self::Setup(_) => "setup",
            Self::UpdateNotes => "update-notes",
            Self::Settings => "settings",
            Self::Connect => "connect",
            Self::TourPrep(_) => "tour-prep",
            Self::Why(_) => "why",
            Self::Insight(_) => "insight",
            Self::ToolsMenu => "tools-menu",
            Self::RunMenu => "run-menu",
            Self::RunChooser(_) => "run-chooser",
            Self::TargetMenu => "target-menu",
            Self::AppMenu => "app-menu",
            Self::ViewMenu => "view-menu",
            Self::ViewsMenu => "views-menu",
            Self::Graph(_) => "graph",
            Self::ContextMenu(_) => "context-menu",
            Self::TreeMenu(_) => "tree-menu",
            Self::DataMenu(_) => "data-menu",
            Self::PageMenu(_) => "page-menu",
            Self::BpCondition(_)
            | Self::FakeRun(_)
            | Self::RunConfig(_)
            | Self::PluginPrompt(_)
            | Self::LineNote(_)
            | Self::ReadingNote(_)
            | Self::Finder
            | Self::Hover(_) => return None,
        })
    }

    /// Which dialog it is, told apart from another in its place — the next
    /// of several questions asked in turn too: the keyboard's ring goes to
    /// the first row of a menu come up in another's place.
    pub(crate) fn scene(&self) -> String {
        match self {
            Self::LspCommand(_, number, _) => format!("lsp-command#{number}"),
            Self::LspConsent(_, number, _) => format!("lsp-consent#{number}"),
            Self::PluginInstall(_, number, _) => format!("plugin-install#{number}"),
            Self::PluginPrompt(_) => "plugin-prompt".into(),
            Self::Graph(overlay) => format!("graph:{overlay:?}"),
            Self::BpCondition(_) => "bp-condition".into(),
            Self::FakeRun(_) => "fake-run".into(),
            Self::RunConfig(_) => "run-config".into(),
            Self::LineNote(_) => "line-note".into(),
            Self::ReadingNote(_) => "reading-note".into(),
            Self::Finder => "finder".into(),
            Self::Hover(_) => "hover".into(),
            other => other.leaves_focus().unwrap_or("overlay").into(),
        }
    }

    /// Whether this overlay holds the keys of what is under it: every one
    /// but the hover peek, which asks for none (the Esc every overlay takes
    /// aside, `escape_message`). A time-travel session under one takes none
    /// of its chords (`App::handle_key`).
    pub(crate) fn holds_keys(&self) -> bool {
        !matches!(self, Self::Hover(_))
    }

    /// Whether Enter presses its main button, as its "yes" by voice does:
    /// a sheet opened from a shortcut — Explain All's cost sheet — took no
    /// Enter. Explain All's sheet once
    /// its estimate has stood to be read ([`crate::app::setup::SHEET_READ`]),
    /// and a fake run's inputs (whose fields send Run on Enter too). Not a
    /// first open's sheet or Set Up's, whose Open and Apply download
    /// language servers and give them leave to build the project; not a
    /// question of trust (a language server's command, a host's key);
    /// nothing else that installs or starts something.
    pub(crate) fn enter_answers(&self, app: &App) -> bool {
        match self {
            Self::Setup(setup) => {
                setup.mode == crate::app::setup::SetupMode::Explain
                    && app
                        .setup_counted_at
                        .is_some_and(|at| at.elapsed() >= crate::app::setup::SHEET_READ)
            }
            Self::FakeRun(_) | Self::RunConfig(_) => true,
            _ => false,
        }
    }

    /// Whether it is a menu: a list of rows, one pressed and it goes —
    /// the arrows walk it.
    pub(crate) fn is_menu(&self) -> bool {
        matches!(
            self,
            Self::ToolsMenu
                | Self::RunMenu
                | Self::RunChooser(_)
                | Self::TargetMenu
                | Self::AppMenu
                | Self::ViewMenu
                | Self::ViewsMenu
                | Self::ContextMenu(_)
                | Self::TreeMenu(_)
                | Self::DataMenu(_)
                | Self::PageMenu(_)
        )
    }

    fn view(self, app: &'a App) -> Element<'a, Message> {
        match self {
            // Each Allow is drawn enabled once its question has been within
            // reach long enough to be read, where it is (`App::asked`).
            Self::Consent(root) => {
                consent_sheet(app, root, app.asked(Question::Project(root.to_path_buf())))
            }
            Self::Setup(s) => setup::setup_sheet(app, &s.root, Some(s), true),
            Self::LspCommand(pending, number, waiting) => lsp_command_modal(
                pending,
                number,
                waiting,
                app.asked(Question::LspCommand(number)),
            ),
            Self::LspConsent(consent, number, waiting) => lsp_consent_modal(
                consent,
                number,
                waiting,
                app.asked(Question::LspConsent(number)),
            ),
            Self::PluginInstall(pending, number, waiting) => plugin_install_modal(
                pending,
                number,
                waiting,
                app.asked(Question::Plugin(number)),
                &app.install_keys(pending),
                app.window_height,
            ),
            Self::PluginPrompt(prompt) => plugin_prompt_modal(prompt),
            Self::PluginConfirm(confirm) => plugins::plugin_confirm_modal(confirm),
            Self::UpdateNotes => update_notes_modal(app),
            Self::Settings => settings_modal(app),
            Self::Connect => connect_modal(app),
            Self::TourPrep(prep) => tutorial::tour_prep_sheet(app, prep),
            Self::BpCondition(edit) => bp_condition_modal(app, edit),
            Self::FakeRun(sheet) => fake_sheet(app.main_window, sheet),
            Self::LineNote(edit) => line_note_modal(app, edit),
            Self::ReadingNote(edit) => reading_note_modal(app, edit),
            Self::Why(bw) => why_modal(app, bw),
            Self::Insight(insight) => insight_modal(app, insight),
            Self::ToolsMenu => tools_menu(app),
            Self::RunMenu => toolbar::run_menu(app),
            Self::RunChooser(chooser) => toolbar::run_chooser(app, chooser),
            Self::RunConfig(edit) => runconfig::run_config_sheet(edit),
            Self::TargetMenu => target_menu(app),
            Self::AppMenu => app_menu(app),
            Self::ViewMenu => view_menu(app),
            Self::ViewsMenu => toolbar::views_menu(app),
            Self::Graph(overlay) => project_graph_modal(app, overlay),
            Self::Finder => finder_modal(app),
            Self::ContextMenu(menu) => context_menu(app, menu),
            Self::TreeMenu(menu) => overlays::tree_menu(app, menu),
            Self::DataMenu(menu) => data::data_menu(app, menu),
            Self::PageMenu(menu) => media::page_menu(app, menu),
            Self::Hover(hover) => hover_tooltip(app, hover, code_floor(app)),
        }
    }

    /// What the overlay is called where it is opened, in English — as it is
    /// put away by voice: "close the call graph", "hide Settings". `None`
    /// for what goes by no name of its own (a menu, a prompt).
    pub(crate) fn name(&self) -> Option<&'static str> {
        match self {
            Self::Graph(overlay) => Some(graph::graph_title(*overlay)),
            Self::Settings => Some(tr_noop!("Settings")),
            Self::FakeRun(sheet) => Some(if sheet.debug {
                tr_noop!("Fake Debug")
            } else {
                tr_noop!("Fake Run")
            }),
            _ => None,
        }
    }

    /// The message that dismisses this overlay — the same one its Cancel /
    /// Close control or a backdrop click sends. For the consent prompts that
    /// is the decline, as Escape means cancel: a first open's × (the project
    /// not opened — its Not now opens it, set up with nothing), a command's
    /// "Don't Run".
    pub(crate) fn dismiss_message(&self) -> Message {
        match self {
            Self::Consent(root) => Message::Project(ProjectMsg::ConsentDenied(root.to_path_buf())),
            Self::LspCommand(_, number, _) => Message::Lsp(LspMsg::CommandDismissed(*number)),
            Self::LspConsent(_, number, _) => Message::Lsp(LspMsg::ConsentDismissed(*number)),
            Self::PluginInstall(_, number, _) => {
                Message::Plugin(crate::app::plugins::PluginMsg::InstallDismissed(*number))
            }
            Self::PluginPrompt(_) => Message::Plugin(crate::app::plugins::PluginMsg::PromptCancel),
            Self::PluginConfirm(_) => {
                Message::Plugin(crate::app::plugins::PluginMsg::ConfirmDismissed)
            }
            Self::Setup(_) => Message::Project(ProjectMsg::SetupClose),
            Self::UpdateNotes => Message::Updater(UpdaterMsg::CloseNotes),
            Self::Settings => Message::Settings(SettingsMsg::Close),
            Self::Connect => Message::Connect(ConnectMsg::Close),
            Self::TourPrep(_) => Message::Tutorial(TutorialMsg::PrepClose),
            Self::BpCondition(_) => Message::Debug(DebugMsg::BpConditionCancel),
            Self::FakeRun(_) => Message::Fake(crate::FakeMsg::CloseSheet),
            Self::LineNote(_) => Message::Reading(ReadingMsg::LineNoteCancel),
            Self::ReadingNote(_) => Message::Reading(ReadingMsg::NoteEditCancel),
            Self::Why(_) => Message::TimeTravel(TimeTravelMsg::BlameWhyClose),
            Self::Insight(_) => Message::Hover(HoverMsg::InsightClose),
            Self::ToolsMenu => Message::Window(WindowMsg::ToggleToolsMenu),
            Self::RunMenu => Message::Window(WindowMsg::ToggleRunMenu),
            Self::RunChooser(_) => Message::Debug(DebugMsg::ChooserClose),
            Self::RunConfig(_) => Message::Debug(DebugMsg::ConfigCancel),
            Self::TargetMenu => Message::Window(WindowMsg::ToggleTargetMenu),
            Self::AppMenu => Message::Window(WindowMsg::ToggleAppMenu),
            Self::ViewMenu => Message::Window(WindowMsg::ToggleViewMenu),
            Self::ViewsMenu => Message::Window(WindowMsg::ToggleViewsMenu),
            Self::Graph(_) => Message::Graph(GraphMsg::CloseOverlay),
            Self::Finder => Message::Nav(NavMsg::FinderClosed),
            Self::ContextMenu(_) => Message::Hover(HoverMsg::ContextMenuClosed),
            Self::TreeMenu(_) => Message::Project(ProjectMsg::TreeMenuClosed),
            Self::DataMenu(menu) => Message::Editor(EditorMsg::Data(
                menu.pane,
                crate::app::data::DataMsg::MenuClosed,
            )),
            Self::PageMenu(_) => Message::Editor(EditorMsg::Sync(SyncMsg::MenuClosed)),
            // Not `HoverMsg::Cleared`: that one keeps a peek the pointer rests in.
            // Unpinning drops the peek wherever the pointer is.
            Self::Hover(_) => Message::Hover(HoverMsg::Pin(false)),
        }
    }
}

/// The lowest a peek or tip over the code reaches: over the code, not the
/// panel under it nor the status bar.
fn code_floor(app: &App) -> f32 {
    app.window_height
        - STATUSBAR_H
        - if app.show_bottom {
            app.bottom_shown_height()
        } else {
            0.0
        }
}

/// What Escape does while an overlay is up: dismiss the topmost one. `None`
/// when nothing is layered over the app (Escape then falls through to the
/// find bar / selection handling).
pub(crate) fn escape_message(app: &App) -> Option<Message> {
    match active_overlay(app) {
        // A map's search is cleared before the map is closed.
        Some(ActiveOverlay::Graph(_)) if !app.graph_search.is_empty() => {
            Some(Message::Graph(GraphMsg::Search(String::new())))
        }
        // The picked node's panel is put away before the map is.
        Some(ActiveOverlay::Graph(_)) if app.proj.graph_pick.is_some() && node_panel_fits(app) => {
            Some(Message::Graph(GraphMsg::Picked(None)))
        }
        // One plugin's page is left for the list it was opened from.
        Some(ActiveOverlay::Settings)
            if app.settings.page == crate::SettingsPage::Plugins && app.plugins.page.is_some() =>
        {
            Some(Message::Plugin(crate::app::plugins::PluginMsg::LeavePage))
        }
        overlay => overlay.map(|o| o.dismiss_message()),
    }
}

/// The window's view.
///
/// Every region sits in a slot that is always present — a zero-size [`slot`]
/// while the region is hidden — so the widget tree keeps one shape however
/// panels come and go. iced pairs widget state with widgets by position: when
/// opening the sidebar, the bottom panel, the update banner or the tutorial
/// inserted a sibling in front of the code view (or nested it one level
/// deeper), its scrollable was rebuilt at offset 0 and reported that offset,
/// throwing the reader back to the top of the file.
pub fn view(app: &App) -> Element<'_, Message> {
    // Jump mode's codes, when they are up, go on what is built now.
    // So they do for the tour's step on Jump Mode, to be looked at: on the
    // window under it, which no press of theirs reaches.
    let shown = tour_shows_codes(app);
    jump::begin(app.jump.is_some() || app.ring.is_some() || shown);
    picker::set_open(app.picker.as_ref());
    heard::layer(heard::Layer::Window);
    // The divider says where the pointer is in the window; the sidebar is
    // inside its frame.
    let frame = app.window_frame;
    let left: Element<'_, Message> = if app.show_left_sidebar {
        sidebar(app)
    } else {
        slot()
    };
    // The sidebar's divider lies just past its edge, over the sheet's own,
    // in a layer of its own: not over the sidebar's padding, where its lists'
    // scrollbars run, nor drawn over the sheet's shadow at rest, and thin
    // enough to end before the gutter's breakpoint dots. The sidebar's edge
    // follows the divider's middle less half its width: the edge is the
    // divider's near side. Lit, it runs down the sheet's straight edge only,
    // ending where the sheet's corners start to round.
    let grip: Element<'_, Message> = if app.show_left_sidebar {
        let half = crate::resize::EDGE_GRIP / 2.0;
        row![
            space().width(Length::Fixed(app.sidebar_width)),
            crate::resize::Divider::vertical(move |v| {
                Message::Window(WindowMsg::ResizeSidebar(v - frame - half))
            })
            .panel(crate::resize::Panel::Before)
            .thickness(crate::resize::EDGE_GRIP)
            .inset(theme::SHEET_RADIUS),
        ]
        .height(Fill)
        .into()
    } else {
        slot()
    };
    // The sidebar on the chrome, the code's sheet raised beside it, and the
    // tool strip down the right edge; over them, the sidebar's divider.
    let main = stack![row![left, sheet(app), tool_strip(app)].height(Fill), grip,].height(Fill);
    // A slim "update available" / download-progress banner sits between the
    // toolbar and the content, reading as an extension of the toolbar chrome.
    let banner = update_banner(app).unwrap_or_else(slot);
    // The title bar's controls are the keyboard ring's last stops.
    let bar = toolbar(app);
    let base = container(column![bar, banner, main, statusbar(app)])
        .width(Fill)
        .height(Fill)
        .style(theme::chrome);
    let base = jump::scope(base, ring::ScopeTag::Layer(heard::Layer::Window));

    // The floating Ask window (or its launcher) over the window; over it,
    // the overlay layer (at most one overlay), so the palette or a menu
    // opens above Ask too; and, above everything, the tutorial — whose
    // callout stays on top while it drives the UI underneath.
    // Each layer said as it is built, for what voice may press
    // (`heard::gather`): a dialog holding the keys leaves nothing under it.
    heard::layer(heard::Layer::Ask);
    let ask = jump::scope(ask_layer(app), ring::ScopeTag::Layer(heard::Layer::Ask));
    let overlay = active_overlay(app).map_or_else(slot, |o| {
        let layer = if o.holds_keys() {
            heard::Layer::Overlay
        } else {
            heard::Layer::Window
        };
        heard::layer(layer);
        jump::scope(o.view(app), ring::ScopeTag::Layer(layer))
    });
    heard::layer(heard::Layer::Tutorial);
    if shown {
        jump::quiet();
    }
    let tutorial = if app.tutorial.is_some() {
        jump::scope(
            tutorial_overlay(app),
            ring::ScopeTag::Layer(heard::Layer::Tutorial),
        )
    } else {
        slot()
    };
    // Inside the frame Clew draws round its borderless window (none on macOS
    // or maximized: padding 0, the same tree), every layer, so all of them
    // share one origin; the resize grips at the window's very edge.
    // A gutter line's tip, over the code and under all else: none while
    // anything is layered over the window.
    let gutter = if active_overlay(app).is_none() {
        overlays::gutter_tip(app, code_floor(app))
    } else {
        None
    }
    .unwrap_or_else(slot);
    let framed = container(stack![base, gutter, ask, overlay, tutorial])
        .padding(app.window_frame)
        .style(theme::window_frame(app.window_radius));
    // Whether a widget's own overlay is drawn over it all, and which
    // renderer draws the window (`watch_overlays`); inside the frame, every
    // layer reaching the window's corners rounds its own as they are.
    let inner = (app.window_radius - app.window_frame).max(0.0);
    let window = placed::watch_overlays(
        placed::Known {
            overlay_open: app.overlay_open,
            software_renderer: app.software_renderer,
            corners: inner,
        },
        stack![framed, resize_grips()],
    );
    let up = match (&app.jump, app.ring) {
        (Some(typed), _) => Some(jump::Up::Codes(typed)),
        (None, Some(ask)) => Some(jump::Up::Ring(ask)),
        (None, None) => shown.then_some(jump::Up::Codes("")),
    };
    // The tutorial, a shortcut being typed, jump mode's codes, a terminal:
    // their keys are their own, Tab too — in a terminal it completes what
    // is typed.
    let tab = app.tutorial.is_none()
        && app.rebinding.is_none()
        && app.jump.is_none()
        && !app.terminal_has_keys();
    // What is on top, whether or not it has a control of its own: a dialog
    // with none (the finder with no match) still has the window under it.
    let dialog = active_overlay(app).filter(ActiveOverlay::holds_keys);
    let top = if shown {
        jump::OnTop {
            layer: heard::Layer::Window,
            scene: None,
        }
    } else if app.tutorial.is_some() {
        jump::OnTop {
            layer: heard::Layer::Tutorial,
            scene: None,
        }
    } else if let Some(dialog) = dialog {
        jump::OnTop {
            layer: heard::Layer::Overlay,
            scene: Some(dialog.scene()),
        }
    } else {
        jump::OnTop {
            layer: heard::Layer::Ask,
            scene: None,
        }
    };
    jump::root(
        window,
        up,
        app.ask_view == crate::AskView::Expanded,
        app.main_window,
        tab,
        top,
    )
}

/// The width of the frame drawn round the window: the design's 1 px border
/// on Linux and Windows, whose window is borderless; none on macOS, whose
/// window keeps the system's frame, nor on a window filling the screen.
pub(crate) fn window_frame_for(full: bool) -> f32 {
    if cfg!(target_os = "macos") || full {
        0.0
    } else {
        WINDOW_BORDER
    }
}

/// The design's window border.
const WINDOW_BORDER: f32 = 1.0;

/// The radius Clew rounds its window's corners to: the design's 12 on
/// Linux and Windows, where Clew draws the window whole, while the window
/// does not fill the screen and its corners can be left clear (`clear`:
/// the window system composites it, and the renderer leaves them so; see
/// `app::corners`). None elsewhere: macOS rounds the window itself
/// (`macos::WINDOW_RADIUS`), and so does Windows 11 a window whose corners
/// cannot be left clear (`window_settings`).
pub(crate) fn window_radius_for(full: bool, clear: bool) -> f32 {
    if !cfg!(target_os = "macos") && clear && !full {
        WINDOW_RADIUS
    } else {
        0.0
    }
}

/// The design's window corner.
pub(crate) const WINDOW_RADIUS: f32 = 12.0;

/// How wide the band along each edge is where a drag resizes the window.
const GRIP: f32 = 4.0;

/// The window's edges and corners, where a drag resizes it. On Linux and
/// Windows the window is borderless — clew draws its own controls — and a
/// borderless window has no frame of the system's to be resized by: these
/// thin bands, over everything, are that frame. Between them is empty space,
/// which takes no event and shows no cursor, so everything under it works as
/// before. On macOS the window keeps the system's frame (`window_settings`).
fn resize_grips<'a>() -> Element<'a, Message> {
    if cfg!(target_os = "macos") {
        return slot();
    }
    use iced::mouse::Interaction as Cursor;
    use iced::window::Direction as Edge;
    let grip =
        |edge: Edge, cursor: Cursor, width: Length, height: Length| -> Element<'a, Message> {
            mouse_area(space().width(width).height(height))
                .on_press(Message::Window(WindowMsg::ResizeDragged(edge)))
                .interaction(cursor)
                .into()
        };
    let (band, corner) = (Length::Fixed(GRIP), Length::Fixed(GRIP * 2.0));
    let top = row![
        grip(
            Edge::NorthWest,
            Cursor::ResizingDiagonallyDown,
            corner,
            band
        ),
        grip(Edge::North, Cursor::ResizingVertically, Fill, band),
        grip(Edge::NorthEast, Cursor::ResizingDiagonallyUp, corner, band),
    ];
    let sides = row![
        grip(Edge::West, Cursor::ResizingHorizontally, band, Fill),
        space().width(Fill).height(Fill),
        grip(Edge::East, Cursor::ResizingHorizontally, band, Fill),
    ]
    .height(Fill);
    let bottom = row![
        grip(Edge::SouthWest, Cursor::ResizingDiagonallyUp, corner, band),
        grip(Edge::South, Cursor::ResizingVertically, Fill, band),
        grip(
            Edge::SouthEast,
            Cursor::ResizingDiagonallyDown,
            corner,
            band
        ),
    ];
    column![top, sides, bottom].width(Fill).height(Fill).into()
}

// ---------------------------------------------------------------- hover tooltip
