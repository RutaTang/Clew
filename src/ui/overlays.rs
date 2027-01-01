//! Hover tooltip and context menu; shared text/path helpers.

use super::*;

/// Gap between a line of the code and the hover peek below (or above) it.
const PEEK_GAP: f32 = 4.0;
/// Width of the right-click menu as designed: wider where a row needs it.
pub(super) const MENU_W: f32 = 210.0;

/// The code's hover peek, kept above `floor` where it fits there (see
/// [`Anchored::floor`]).
pub(crate) fn hover_tooltip<'a>(
    app: &'a App,
    h: &'a crate::HoverState,
    floor: f32,
) -> Element<'a, Message> {
    // Nothing to say (no summary, no LSP text, no diagnostic): show nothing
    // rather than an empty box — an empty peek reads as "hover is broken".
    if !h.says_something() {
        return slot();
    }
    let mut parts: Vec<Element<'_, Message>> = Vec::new();
    // The LSP diagnostic first — if the symbol is underlined, the reason is
    // the most useful thing to surface (VS Code shows it on hover too) — in
    // its underline's colour: an error was said in a warning's.
    if let Some(d) = &h.diagnostic {
        let color = super::problems::severity_color(d.severity);
        parts.push(text(d.words.clone()).size(ts::BODY).color(color).into());
    }
    // clew's cached one-liner next, in accent so it reads as a summary, not code.
    if let Some(s) = &h.summary {
        parts.push(text(s.clone()).size(ts::BODY).color(theme::accent()).into());
    }
    // The language server's answer, set as markdown: its signature as
    // code, its docs as text.
    parts.extend(super::explain_view::render_prepared(app, &h.prepared));
    // The local peek's or the debugger's text below (monospace), trimmed if
    // very long.
    if let Some(t) = &h.text {
        let shown: String = if t.chars().count() > 1200 {
            t.chars().take(1200).collect::<String>() + "…"
        } else {
            t.clone()
        };
        parts.push(
            text(shown)
                .size(ts::BODY)
                .font(crate::fonts::CODE)
                .color(theme::fg())
                .into(),
        );
    }

    // What scrolls to just inside the card's right edge, the bar there:
    // its room is kept by what scrolls.
    let pad = Padding {
        right: 2.0,
        ..Padding::new(8.0)
    };
    // Over a formula alone it is as wide as the formula is. Set in the
    // middle of its line, a short one stood in the widest card there is,
    // over the code it is read beside.
    let alone = (parts.len() == 1)
        .then(|| super::explain_view::width_of_a_formula(app, &h.prepared))
        .flatten();
    let width = alone.map_or(PEEK_MAX_W, |formula| {
        (formula + super::chrome::BAR_GUTTER + pad.left + pad.right).min(PEEK_MAX_W)
    });
    let panel = container(
        scrollable(
            Column::with_children(parts)
                .spacing(8)
                .padding(iced::padding::right(super::chrome::BAR_GUTTER)),
        )
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(iced::Length::Shrink),
    )
    .max_width(width)
    .max_height(PEEK_MAX_H)
    .padding(pad)
    .style(theme::modal_panel);

    // Pin the peek while the cursor is inside it, so it can be moved into,
    // read, and scrolled rather than vanishing the instant the cursor leaves
    // the symbol.
    let interactive = mouse_area(panel)
        .on_enter(Message::Hover(HoverMsg::Pin(true)))
        .on_exit(Message::Hover(HoverMsg::Pin(false)))
        // Swallow wheel events the inner scrollable released at its top/bottom
        // edge so overscroll doesn't chain through to the editor behind. The
        // scrollable captures the event whenever it actually moves; mouse_area
        // only reaches this handler (and calls capture_event) when it didn't.
        .on_scroll(|_| Message::Noop);

    // Just under the hovered word, its words beginning where the word does —
    // or the whole of what it is of, a formula or a reference — flipped above
    // it near the bottom edge and slid left near the right edge, placed from
    // the peek's measured size, so it always shows in full. Hung from where
    // the pointer had come into the word, it began anywhere along it, and from
    // the top it covered the line it was about.
    let back = h.over.as_ref().map_or(0, |over| over.back) as f32 * app.code_column();
    let code = super::code_rect(app, app.proj.hover_point.map_or(app.proj.active, |p| p.0));
    let back = if back > crate::codeview::FAR {
        0.0
    } else {
        back
    };
    let from = (h.x - back).max(code.map_or(0.0, |code| code.x).min(h.x));
    //
    // Opaque, as the context menu is: the peek's text reports no mouse
    // interaction of its own, so the stack left the cursor to the code view
    // under it, and a click on the peek moved the caret (or, with ⌘, jumped
    // to a definition) at the hidden code beneath.
    Anchored::new(
        opaque(interactive),
        iced::Point::new(from - pad.left, h.y),
        Anchoring::Below {
            height: app.line_height(),
            gap: PEEK_GAP,
        },
    )
    .floor(floor)
    .wall(super::sheet::sheet_content_right(app.window_width))
    .into()
}

/// What gutter line `line` (0-based) of `pane` says, if anything: a
/// breakpoint, with its condition or why it won't stop there, and the
/// reader's note on the line, or on the symbol starting there. The dot and
/// the ribbon said neither; a condition was read only by opening its dialog
/// again.
pub(crate) fn gutter_words(app: &App, pane: usize, line: usize) -> Option<String> {
    let v = app.proj.panes.get(pane).and_then(Option::as_ref)?;
    let mut said = Vec::new();
    if let Some(bp) = app
        .debug
        .breakpoints
        .get(&v.abs)
        .and_then(|m| m.get(&(line + 1)))
    {
        said.push(match (&bp.condition, bp.verified) {
            // The hollow dot: what it means said where it is.
            (_, Some(false)) => {
                tr!("The debugger couldn't set this breakpoint, so it won't stop here").to_string()
            }
            (Some(condition), _) => {
                tr!(
                    "Breaks when {condition}. Click to remove, right-click to edit",
                    condition = condition
                )
            }
            (None, _) => tr!("Breakpoint. Click to remove").to_string(),
        });
    }
    // A ▶ (drawn where no breakpoint is): what a click on it offers.
    if said.is_empty() && app.run_marks(v).contains(&(line + 1)) {
        use clew_core::runnables::RunnableKind;
        let found = v.runnables();
        if let Some(r) = found.iter().find(|r| r.line == line + 1) {
            said.push(match r.kind {
                RunnableKind::Test => tr!("Run or Debug {test}", test = r.name),
                RunnableKind::Tests => tr!("Run or Debug the Tests in {name}", name = r.name),
                RunnableKind::Doctest => match r.name.is_empty() {
                    true => tr!("Run This Example").to_string(),
                    false => tr!("Run This Example of {item}", item = r.name),
                },
                // Named without reading the package (this is drawn each
                // frame): Rust's `main`; any other language's by its file
                // (a Python block's, a Go `main`'s) — Lean's and a
                // document's run, but have no debugger.
                RunnableKind::Main => {
                    let program = match v.lang_key {
                        Some(lang) if lang != "rust" => v
                            .abs
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| r.name.clone()),
                        _ => r.name.clone(),
                    };
                    match crate::app::debug::has_debugger(v.lang_key) {
                        false => tr!("Run {program}", program = program),
                        true => tr!("Run or Debug {program}", program = program),
                    }
                }
            });
        }
    }
    // The reader's own words, as they wrote them. (A line an earlier Clew
    // bookmarked with nothing written says nothing.)
    if let Some((_, note)) = app.note_on_line(v, line + 1)
        && !note.is_empty()
    {
        said.push(note.to_string());
    }
    (!said.is_empty()).then(|| said.join("\n"))
}

/// The gutter line's tip ([`gutter_words`]), once the pointer has rested
/// there — below the line as the code's peek is, kept above `floor`.
/// Nothing while the code has scrolled under the pointer since: the line
/// it named is no longer the one there.
pub(crate) fn gutter_tip(app: &App, floor: f32) -> Option<Element<'_, Message>> {
    let tip = app.proj.gutter_tip.as_ref().filter(|t| t.shown)?;
    let v = app.proj.panes.get(tip.pane).and_then(Option::as_ref)?;
    if (v.scroll_x, v.scroll_y) != tip.scroll {
        return None;
    }
    let words = gutter_words(app, tip.pane, tip.line)?;
    Some(
        Anchored::new(
            super::toolbar::tip_bubble(words),
            // From where the gutter's marks begin.
            iced::Point::new(tip.x + 4.0, tip.y),
            Anchoring::Below {
                height: app.line_height(),
                gap: PEEK_GAP,
            },
        )
        .floor(floor)
        .wall(super::sheet::sheet_content_right(app.window_width))
        .into(),
    )
}

// ---------------------------------------------------------------- context menu

/// Whether the line the code menu is open on has a breakpoint with a
/// condition.
fn menu_bp_condition(app: &App, menu: &crate::ContextMenu) -> bool {
    app.proj
        .panes
        .get(menu.pane)
        .and_then(Option::as_ref)
        .and_then(|v| app.debug.breakpoints.get(&v.abs))
        .and_then(|m| m.get(&(menu.line + 1)))
        .is_some_and(|bp| bp.condition.is_some())
}

pub(crate) fn context_menu<'a>(app: &App, menu: &'a crate::ContextMenu) -> Element<'a, Message> {
    use crate::GotoKind;

    // A row: its words, what it does, the keys that do it in the code (the
    // `g` pairs, a shortcut), and whether it can do it now — what only the
    // language server answers waits for it.
    struct Row {
        label: std::borrow::Cow<'static, str>,
        msg: Message,
        keys: Option<String>,
        able: bool,
        /// Its mark, before its words: every row has one, as every menu's
        /// rows do — the spark, in the accent, for what the model answers.
        icon: Glyph,
        /// Spends an AI call: said where the pointer rests on it.
        spends: bool,
    }
    let keys = |k: &str| Some(k.to_string());
    let goto = |kind: GotoKind, k: &str| Row {
        label: kind.label().into(),
        msg: Message::Hover(HoverMsg::ContextGoto(kind)),
        keys: keys(k),
        able: match (menu.document, kind) {
            (Some(here), GotoKind::Definition) => here.definition,
            (Some(here), GotoKind::References) => here.references,
            // (A text has no types.)
            (Some(_), _) => false,
            (None, _) => menu.served,
        },
        // Where it is made; its type, a thing of its own; the code that
        // makes it work; and who names it, listed as a search's finds.
        icon: match kind {
            GotoKind::Definition => Glyph::GoTo,
            GotoKind::TypeDefinition => Glyph::Cube,
            GotoKind::Implementation => Glyph::Braces,
            GotoKind::References => Glyph::SearchCode,
        },
        spends: false,
    };
    // F12 and ⇧F12, as most editors name them — where most learn them; the
    // `g` pairs, which only reading-key users know, hid them.
    let refs = crate::keymap::local_keys("⇧F12");
    // Where it is — its definition, its type's, its implementations — then
    // who uses it: Find References stood between Go to Definition and the
    // two that read with it.
    let mut navigate = vec![
        goto(GotoKind::Definition, "F12"),
        goto(GotoKind::TypeDefinition, "gy"),
        goto(GotoKind::Implementation, "gi"),
        goto(GotoKind::References, &refs),
        Row {
            label: tr!("Call Hierarchy").into(),
            msg: Message::Calls(CallsMsg::FromMenu),
            keys: keys("gc"),
            able: menu.document.map_or(menu.served, |here| here.calls),
            icon: Glyph::Network,
            spends: false,
        },
    ];
    let lang = app
        .proj
        .panes
        .get(menu.pane)
        .and_then(Option::as_ref)
        .and_then(|v| v.lang_key);
    let plain = |icon: Glyph, label: &'static str, msg: Message| Row {
        label: label.into(),
        msg,
        keys: None,
        able: true,
        icon,
        spends: false,
    };
    // In a document, what is printed of it here.
    if let Some(able) = app.source_has_pdf(menu.pane) {
        let go = Message::Editor(EditorMsg::Sync(SyncMsg::GoToPdf));
        navigate.push(Row {
            able,
            ..plain(Glyph::Sync, tr!("Go to PDF"), go)
        });
    }
    // The model's: the spark, and one AI call.
    let asked = |label: &'static str, msg: Message| Row {
        icon: Glyph::Sparkle,
        spends: true,
        ..plain(Glyph::Sparkle, label, msg)
    };
    let insight_icon = |kind: crate::InsightKind| match kind {
        crate::InsightKind::ExpandMacro => Glyph::Hash,
        crate::InsightKind::GoalState => Glyph::Turnstile,
        crate::InsightKind::TypeAtPoint => Glyph::Cube,
        crate::InsightKind::MemoryLayout => Glyph::MemoryLayout,
        crate::InsightKind::RelatedTests => Glyph::Flask,
    };
    // A closer look at what is here, no model asked: its docs, where its
    // value goes, and what its language can say of it. The language's rows
    // ended the list of places to go, nine rows long in Rust.
    let mut look = vec![
        Row {
            able: menu.document.is_none_or(|here| here.docs),
            ..plain(
                Glyph::Book,
                tr!("View Docs"),
                Message::Docs(DocsMsg::ViewFromMenu),
            )
        },
        Row {
            able: menu.document.is_none(),
            keys: Some(app.keymap.chord(crate::keymap::Action::TraceValue).caps()),
            ..plain(
                Glyph::Flow,
                tr!("Value Flow"),
                Message::Flow(crate::FlowMsg::FromMenu),
            )
        },
    ];
    // The language's own action, for a file whose language has one: its
    // language server's to answer — but C and C++'s macros, which Clew
    // reads itself. It was offered with no server, and pressed said only
    // that none was running.
    if let Some(kind) = menu.insight {
        look.push(Row {
            label: kind.label().into(),
            msg: Message::Hover(HoverMsg::Insight),
            keys: keys("ge"),
            able: menu.served || matches!(lang, Some("c" | "cpp")),
            icon: insight_icon(kind),
            spends: false,
        });
    }
    // And its others (Rust: a type's memory layout, an item's tests),
    // which only its language server can answer.
    for &kind in lang.map_or(&[][..], crate::InsightKind::more_for_lang) {
        look.push(Row {
            label: kind.label().into(),
            msg: Message::Hover(HoverMsg::InsightOf(kind)),
            keys: None,
            able: menu.served,
            icon: insight_icon(kind),
            spends: false,
        });
    }
    // A Lean proof, walked one tactic at a time.
    if lang == Some("lean") {
        look.push(Row {
            label: tr!("Step Through Proof").into(),
            msg: Message::Proof(crate::ProofMsg::FromMenu),
            keys: None,
            able: menu.served,
            icon: Glyph::StepOver,
            spends: false,
        });
    }
    // What is selected, copied: the menu had no Copy, with text selected.
    // First, and apart: it led the places to go, as one of them.
    let selected = app
        .proj
        .panes
        .get(menu.pane)
        .and_then(Option::as_ref)
        .is_some_and(|v| v.selection_ordered().is_some_and(|(a, b)| a != b));
    let mut clipboard = Vec::new();
    if selected {
        clipboard.push(Row {
            keys: Some(
                app.keymap
                    .chord(crate::keymap::Action::CopySelection)
                    .caps(),
            ),
            ..plain(
                Glyph::Copy,
                tr!("Copy"),
                Message::Editor(EditorMsg::CopySelection),
            )
        });
    }
    // The commands of the plugins turned on that ask to be here
    // (`where = "code"`): run at the line clicked.
    // Named as the palette names them, two alike told apart.
    let clews = app.clews_commands();
    let plugins: Vec<Row> = app
        .plugin_offers(&clews)
        .into_iter()
        .filter(|o| o.command.place == clew_plugin::manifest::Place::Code)
        .map(|o| Row {
            label: o.shown.into(),
            msg: Message::Plugin(crate::app::plugins::PluginMsg::RunFromMenu {
                id: o.plugin.id.clone(),
                command: o.command.id.clone(),
            }),
            keys: app
                .plugin_chord(&o.plugin.id, &o.command.id)
                .map(|chord| chord.caps()),
            able: true,
            // The icon it has on the tool strip, where it has one: the
            // same command, the same mark.
            icon: super::plugins::plugin_icon(o.command.icon.as_deref().unwrap_or_default()),
            spends: false,
        })
        .collect();
    // In groups, each one thing a reader came to do: copy what is
    // selected; go somewhere; ask the model about what is here; look
    // closer at it; the plugins'; the reader's own marks; run it; stop in
    // it. One group held the docs, the value's flow, the fake runs and the
    // model's answers, its marks on every other row.
    let mut groups = vec![
        clipboard,
        navigate,
        // The model asked: what it is, why it is here, and the reader's
        // own question of it.
        vec![
            asked(tr!("Explain"), Message::Explain(ExplainMsg::FromMenu)),
            asked(
                tr!("Why Is This Here?"),
                Message::TimeTravel(TimeTravelMsg::WhyIsThisHere),
            ),
            plain(
                Glyph::Ask,
                tr!("Add to Ask"),
                Message::Ask(AskMsg::AboutSelection),
            ),
        ],
        look,
        plugins,
        // The reader's own marks: a note on this line (on the symbol that
        // starts here, which its note then follows), and the function,
        // class or type the line is in ticked as understood — by its name,
        // which says what a line inside a method of a class ticks.
        {
            let viewer = app.proj.panes.get(menu.pane).and_then(Option::as_ref);
            let noted = viewer.is_some_and(|v| {
                app.note_on_line(v, menu.line + 1)
                    .is_some_and(|(_, note)| !note.is_empty())
            });
            let mut marks = vec![Row {
                keys: Some(app.keymap.chord(crate::keymap::Action::AddNote).caps()),
                ..plain(
                    Glyph::Note,
                    if noted {
                        tr!("Edit Note…")
                    } else {
                        tr!("Add Note…")
                    },
                    Message::Reading(ReadingMsg::NoteFromMenu),
                )
            }];
            let reading = viewer.and_then(|v| {
                let index = crate::notes::read_through_at(&v.symbols, menu.line + 1)?;
                let key = crate::notes::note_keys(&v.symbols).swap_remove(index);
                let understood =
                    crate::notes::find(&app.proj.notes, &v.rel, &key).is_some_and(|n| n.understood);
                Some((v.symbols[index].name.as_str(), understood))
            });
            if let Some((name, understood)) = reading {
                marks.push(Row {
                    label: if understood {
                        tr!("Mark {name} Not Understood", name = name)
                    } else {
                        tr!("Mark {name} Understood", name = name)
                    }
                    .into(),
                    msg: Message::Reading(ReadingMsg::UnderstoodFromMenu),
                    keys: None,
                    able: true,
                    // What the press leaves it: ticked, or open again.
                    icon: if understood {
                        Glyph::Circle
                    } else {
                        Glyph::CheckCircle
                    },
                    spends: false,
                });
            }
            marks
        },
        {
            // What Run Test runs from the line, run or debugged, beside
            // where it stops — named, where it is more than the test the
            // line is in: one case of a parametrized test, or a class's or
            // a file's tests. Rust's through Cargo, Python's by pytest.
            let mut debugging = Vec::new();
            // A gutter ▶ on a program's start: it, run or debugged.
            if let Some(gutter) = menu.gutter.as_ref()
                && let Some(main) = gutter.main.as_ref()
            {
                let line = menu.line + 1;
                debugging.push(Row {
                    label: tr!("Run {program}", program = main).into(),
                    msg: Message::Debug(DebugMsg::RunMain {
                        line,
                        no_debug: true,
                    }),
                    keys: None,
                    able: true,
                    icon: Glyph::Play,
                    spends: false,
                });
            }
            if let Some(gutter) = menu.gutter.as_ref().filter(|g| g.debug)
                && let Some(main) = gutter.main.as_ref()
            {
                let line = menu.line + 1;
                debugging.push(Row {
                    label: tr!("Debug {program}", program = main).into(),
                    msg: Message::Debug(DebugMsg::RunMain {
                        line,
                        no_debug: false,
                    }),
                    keys: None,
                    able: true,
                    icon: Glyph::Debug,
                    spends: false,
                });
            }
            if let Some(test) = &menu.test {
                let line = Some(menu.line + 1);
                let (run, debug): (std::borrow::Cow<'static, str>, _) = match test {
                    // Run only: rustdoc builds and runs an example itself.
                    crate::TestAt::Doctest(name) => (tr!("Run {test}", test = name).into(), None),
                    crate::TestAt::One => (tr!("Run Test").into(), Some(tr!("Debug Test").into())),
                    crate::TestAt::Case(name) => (
                        tr!("Run {test}", test = name).into(),
                        Some(tr!("Debug {test}", test = name).into()),
                    ),
                    crate::TestAt::Group(name) => (
                        tr!("Run Tests in {name}", name = name).into(),
                        Some(tr!("Debug Tests in {name}", name = name).into()),
                    ),
                };
                debugging.push(Row {
                    label: run,
                    msg: Message::Debug(DebugMsg::RunTest {
                        line,
                        no_debug: true,
                    }),
                    keys: Some(app.keymap.chord(crate::keymap::Action::RunTest).caps()),
                    able: true,
                    icon: Glyph::Play,
                    spends: false,
                });
                if let Some(debug) = debug {
                    debugging.push(Row {
                        label: debug,
                        msg: Message::Debug(DebugMsg::RunTest {
                            line,
                            no_debug: false,
                        }),
                        keys: Some(app.keymap.chord(crate::keymap::Action::DebugTest).caps()),
                        able: true,
                        icon: Glyph::Debug,
                        spends: false,
                    });
                }
            }
            // Then the model's runs, as the Run menu has them after the
            // real ones: they stood with the docs and the explanations.
            // Not from a gutter ▶, which runs what starts on its line. Off
            // any function they are faded, as the strip's are: pressed,
            // they only said that there was none.
            if menu.gutter.is_none() {
                let able = app.can_fake_at(menu.pane, menu.line + 1);
                debugging.push(Row {
                    keys: Some(app.keymap.chord(crate::keymap::Action::FakeRun).caps()),
                    able,
                    spends: true,
                    ..plain(
                        Glyph::FakeRun,
                        tr!("Fake Run"),
                        Message::Fake(crate::FakeMsg::FromMenu { debug: false }),
                    )
                });
                debugging.push(Row {
                    keys: Some(app.keymap.chord(crate::keymap::Action::FakeDebug).caps()),
                    able,
                    spends: true,
                    ..plain(
                        Glyph::FakeDebug,
                        tr!("Fake Debug"),
                        Message::Fake(crate::FakeMsg::FromMenu { debug: true }),
                    )
                });
            }
            debugging
        },
        vec![
            // Its key, as Settings lists it: the menu showed Ctrl+D on
            // the row over it and nothing on this one. From a ▶, which is
            // drawn only where no breakpoint is, the one it stands in for.
            Row {
                keys: keys("F9"),
                ..plain(
                    Glyph::Breakpoint,
                    if menu.gutter.is_some() {
                        tr!("Add Breakpoint")
                    } else {
                        tr!("Toggle Breakpoint")
                    },
                    Message::Debug(DebugMsg::ToggleBreakpointFromMenu),
                )
            },
            // A condition there already: said as what it opens, to edit
            // it — named as a new one, it hid where an existing condition
            // is read and changed.
            plain(
                Glyph::BreakpointIf,
                if menu_bp_condition(app, menu) {
                    tr!("Edit Condition…")
                } else {
                    tr!("Conditional Breakpoint…")
                },
                Message::Debug(DebugMsg::ConditionalBreakpointFromMenu),
            ),
        ],
    ];
    // No breakpoint is offered where no debugger runs.
    let v = app.proj.panes.get(menu.pane).and_then(Option::as_ref);
    let debugs = crate::app::debug::has_debugger(v.and_then(|v| v.lang_key));
    if !debugs {
        groups.pop();
    }
    // From a gutter ▶: what runs from the line, and its breakpoint.
    if menu.gutter.is_some() {
        let kept = if debugs { 2 } else { 1 };
        groups.drain(..groups.len() - kept);
    }
    // As designed, or as wide as its longest row (its keys too) in the
    // reader's language, so none wraps or is clipped: counted as every
    // menu's rows are (`menu_w`), its gutter, gaps and padding with them —
    // counted short, a long French or Japanese row's keys were cut at the
    // menu's edge.
    let key_w = |k: &Option<String>| {
        k.as_deref().map_or(0.0, |k| {
            super::sheet::text_width(k, ts::SMALL, crate::fonts::UI)
        })
    };
    let widths: Vec<(&str, f32)> = groups
        .iter()
        .flatten()
        .map(|r| (r.label.as_ref(), key_w(&r.keys)))
        .collect();
    let width = super::toolbar::menu_w(MENU_W, &widths, &[]);
    // A window shorter than the menu: its rows scroll in what there is,
    // as the ⋯ menu's do. Pinned at the window's top, a Rust file's menu
    // ran past the foot of a window under 780 high: its last rows, the
    // breakpoint's, could not be reached.
    let shown = groups.iter().filter(|g| !g.is_empty()).count();
    let full = super::toolbar::context_menu_h(widths.len(), shown.saturating_sub(1));
    let room = app.window_height - 2.0 * super::anchored::MARGIN;
    let scrolls = full > room;
    // Its rows as every menu's are, each led by its own mark as the View
    // menu's are — the model's by the spark, in the accent. With a mark on
    // the model's rows alone, the rest stood behind an empty margin: a
    // list half drawn. Set closer than a menu's opened from a button
    // (`toolbar::context_item`): there are twenty of them.
    let row = |r: Row| -> Element<'a, Message> {
        let keys: Element<'a, Message> = match r.keys {
            Some(k) => text(k)
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::None)
                .into(),
            None => slot(),
        };
        let spends = r.spends;
        // The tour points at this one.
        let why = matches!(r.msg, Message::TimeTravel(TimeTravelMsg::WhyIsThisHere));
        let item = super::toolbar::context_item(
            r.icon,
            r.label.into_owned(),
            keys,
            r.able.then_some(r.msg),
        );
        let item = if why {
            super::seen::seen(app.main_window, super::seen::What::WhyRow, item)
        } else {
            item
        };
        if r.able && spends {
            super::toolbar::tip_at(
                item,
                tr!("Uses one AI call"),
                None,
                iced::widget::tooltip::Position::Right,
            )
        } else {
            // One the language server would answer, with none to ask:
            // faded, as it is named.
            item
        }
    };
    let mut items: Vec<Element<'a, Message>> = Vec::new();
    for (i, group) in groups.into_iter().filter(|g| !g.is_empty()).enumerate() {
        if i > 0 {
            items.push(super::toolbar::menu_separator());
        }
        items.extend(group.into_iter().map(row));
    }
    let rows = Column::with_children(items).spacing(super::toolbar::MENU_ROW_SPACING);
    let (rows, width): (Element<'a, Message>, f32) = if scrolls {
        // The app's own bar, in its lane right of the rows.
        let lane = super::chrome::BAR_GUTTER;
        (
            scrollable(rows.padding(iced::padding::right(lane)))
                .direction(super::chrome::thin_scroll())
                .style(theme::cue_scrollbar)
                .height(Length::Fixed(room - 2.0 * super::toolbar::MENU_PAD))
                .into(),
            width + lane,
        )
    } else {
        (rows.into(), width)
    };
    let panel = container(rows)
        .width(width)
        .padding(super::toolbar::MENU_PAD)
        .style(theme::modal_panel);

    // At the click point, opening down-right and flipping up / left at the
    // window edges — from the menu's measured size, not a counted estimate.
    let placed = Anchored::new(
        opaque(panel),
        iced::Point::new(menu.x, menu.y),
        match menu.line_top {
            Some(line_top) => Anchoring::UnderLine { line_top },
            None => Anchoring::Corner,
        },
    );
    // A full-size backdrop closes the menu on any outside click.
    // A click of either button outside it puts it away — a right one going
    // on to what is under it, to open its own menu there.
    super::MenuBackdrop::new(
        mouse_area(placed).on_press(Message::Hover(HoverMsg::ContextMenuClosed)),
        Message::Hover(HoverMsg::ContextMenuClosed),
    )
    .into()
}

/// The file tree's right-click menu, at the click, in groups: open the
/// file — here, in the split view, in its own application — or the folder;
/// where it is on disk — its path, copied, and it in the system's file
/// manager; and the view's own, what the tree leaves out shown in it or no
/// longer. Of no row (`TreeMenu::rel` empty), the last alone.
pub(crate) fn tree_menu<'a>(
    app: &'a App,
    menu: &'a crate::app::state::TreeMenu,
) -> Element<'a, Message> {
    use crate::app::state::TreeAct;
    // A row: its words, what it does and whether it can do it now.
    struct Row {
        label: &'static str,
        act: TreeAct,
        able: bool,
        /// Its mark, before its words: every row has one.
        icon: Glyph,
    }
    let plain = |icon: Glyph, label: &'static str, act: TreeAct| Row {
        label,
        act,
        able: true,
        icon,
    };
    let on_row = !menu.rel.is_empty();
    let open = if !on_row {
        Vec::new()
    } else if menu.dir {
        // The folder as the press leaves it.
        vec![if app.proj.expanded.contains(&menu.rel) {
            plain(Glyph::Folder, tr!("Collapse Folder"), TreeAct::Open)
        } else {
            plain(Glyph::FolderOpen, tr!("Expand Folder"), TreeAct::Open)
        }]
    } else {
        let mut open = vec![
            plain(Glyph::File, tr!("Open"), TreeAct::Open),
            // By the split view's own name, under its own mark.
            plain(
                Glyph::SplitView,
                tr!("Open in Split View"),
                TreeAct::OpenInSplit,
            ),
        ];
        // Only a file on this computer has an application here; and one
        // the system would run is not opened from a reader of code: faded.
        if !app.connection.is_remote() {
            open.push(Row {
                able: menu.opens,
                ..plain(
                    Glyph::AppWindow,
                    tr!("Open in Default App"),
                    TreeAct::OpenInApp,
                )
            });
        }
        open
    };
    let mut on_disk = if on_row {
        vec![
            plain(Glyph::Copy, tr!("Copy Path"), TreeAct::CopyPath),
            plain(
                Glyph::Copy,
                tr!("Copy Relative Path"),
                TreeAct::CopyRelativePath,
            ),
        ]
    } else {
        Vec::new()
    };
    // Only a file on this computer is there to show.
    if on_row && !app.connection.is_remote() {
        on_disk.push(plain(
            Glyph::External,
            super::sheet::reveal_label(),
            TreeAct::Reveal,
        ));
    }
    // What the tree leaves out, as the press leaves it: named for what it
    // does, as the folder's row is.
    let view = vec![plain(
        Glyph::Ignored,
        if app.show_ignored {
            tr!("Hide Ignored Files")
        } else {
            tr!("Show Ignored Files")
        },
        TreeAct::IgnoredFiles,
    )];
    let groups: Vec<Vec<Row>> = [open, on_disk, view]
        .into_iter()
        .filter(|group| !group.is_empty())
        .collect();
    // As designed, or as wide as its longest row in the reader's language
    // (its padding and the panel's), as the code's own menu is: French's
    // "Afficher dans le gestionnaire de fichiers" ran past its edge.
    let widths: Vec<(&str, f32)> = groups.iter().flatten().map(|r| (r.label, 0.0)).collect();
    let width = super::toolbar::menu_w(MENU_W, &widths, &[]);
    // Its rows as the code's own menu has them
    // (`toolbar::context_item`): each led by its mark.
    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    for (i, group) in groups.into_iter().enumerate() {
        if i > 0 {
            rows.push(super::toolbar::menu_separator());
        }
        for r in group {
            rows.push(super::toolbar::context_item(
                r.icon,
                r.label.to_string(),
                slot(),
                r.able
                    .then_some(Message::Project(ProjectMsg::TreeMenuAct(r.act))),
            ));
        }
    }
    let panel = container(Column::with_children(rows).spacing(super::toolbar::MENU_ROW_SPACING))
        .width(Length::Fixed(width))
        .padding(super::toolbar::MENU_PAD)
        .style(theme::modal_panel);
    // The click is told in the window's coordinates, and the menu is laid
    // out inside the window's own frame (a pixel, where Clew draws it: on
    // Linux and Windows): that much back, or it opens a pixel off the
    // pointer.
    let frame = app.window_frame;
    let placed = Anchored::new(
        opaque(panel),
        iced::Point::new(menu.x - frame, menu.y - frame),
        Anchoring::Corner,
    );
    super::MenuBackdrop::new(
        mouse_area(placed).on_press(Message::Project(ProjectMsg::TreeMenuClosed)),
        Message::Project(ProjectMsg::TreeMenuClosed),
    )
    .into()
}

// ---------------------------------------------------------------- server panel

// ------------------------------------------------------------ text helpers

/// The first sentence of a summary, capped, for a compact inline annotation.
pub fn first_sentence(s: &str) -> String {
    // Its first line: a summary that breaks before its first full stop —
    // a heading, a list — put the break in a line drawn as one.
    let s = s.trim().lines().next().unwrap_or("").trim_end();
    let sentence = match s.split_once(". ") {
        Some((first, _)) => first,
        None => s.strip_suffix('.').unwrap_or(s),
    };
    let capped: String = sentence.chars().take(96).collect();
    if capped.chars().count() < sentence.chars().count() {
        format!("{}…", capped.trim_end())
    } else {
        capped
    }
}

/// Truncate to at most `max` characters, appending an ellipsis when cut. Used
/// for single-line list entries whose full text is available on hover.
pub(crate) fn truncate_ellipsis(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        let capped: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{}…", capped.trim_end())
    } else {
        s.to_string()
    }
}

/// Strip inline-code backticks for compact one-line descriptions. These dense
/// rows don't render markdown chips, so raw backticks would otherwise leak in as
/// literal characters (unlike the Overview, which does render them).
pub(crate) fn strip_backticks(s: &str) -> String {
    s.replace('`', "")
}

/// A dim, short secondary description: first sentence, backticks stripped,
/// cut at `max` characters with an ellipsis, wrapped in a narrow panel.
/// Shared by the right-panel call-flow / contains rows so they match the
/// outline rows' treatment instead of hard-cutting mid-word.
pub(crate) fn one_line_desc<'a>(full: &str, max: usize) -> Element<'a, Message> {
    let one = truncate_ellipsis(&first_sentence(&strip_backticks(full)), max);
    // Wrapped, not clipped: cut at a narrow column's edge it ended mid-word
    // ("the final amount to charg"), with no sign more was there.
    container(
        text(one)
            .size(ts::CAPTION)
            .color(theme::dim())
            .wrapping(Wrapping::WordOrGlyph),
    )
    .width(Fill)
    .into()
}

/// Path relative to the project root, for compact display in the overlays.
pub(crate) fn rel_of(app: &App, path: &std::path::Path) -> String {
    match &app.proj.project {
        Some(p) => clew_core::rel_string(path.strip_prefix(&p.root).unwrap_or(path)),
        None => path.to_string_lossy().to_string(),
    }
}
