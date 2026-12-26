//! The native Jupyter notebook view: a vertical list of cells — markdown
//! rendered through the richmd pipeline (math/mermaid included), code cells
//! highlighted like the editor, outputs (text/images/SVG) collapsed by default.
//! Read-only by design: clew renders what the notebook saved; it never
//! executes anything.

use super::*;
// An explicit macro import shadows the glob from `super`, disambiguating
// iced's row! from the prelude macro of the same name.
use iced::widget::row;

/// The notebook pane: all cells in one scrollable, whose scroll id matches the
/// code view's so scroll tracking (`EditorMsg::Scrolled`) keeps working, and
/// whose reader's scroll counts as the code view's does
/// (`reader_scroll_report`).
pub(crate) fn notebook_pane<'a>(
    app: &'a App,
    pane: usize,
    v: &'a Viewer,
    doc: &'a crate::NotebookDoc,
) -> Element<'a, Message> {
    // The goto target (search hit / outline click) gets a highlight ring.
    let target_cell = v.target_line.map(|line| doc.cell_at(line));
    let read_in = super::spots::InPane {
        pane,
        seen: &v.page.seen,
        gone_to: None,
        flipped: None,
    };
    // A hairline between cells makes each cell's extent legible — markdown
    // cells flow freely, so spacing alone doesn't show where one ends.
    let mut cells: Vec<Element<'_, Message>> = Vec::new();
    for (i, cell) in doc.cells.iter().enumerate() {
        if i > 0 {
            cells.push(hairline());
        }
        let drawn = cell_view(app, pane, v, i, cell, target_cell == Some(i));
        let last = i + 1 == doc.cells.len();
        cells.push(super::spots::spot(i, last, read_in, None, drawn));
    }

    let body = scrollable(
        container(
            Column::with_children(cells)
                .spacing(14)
                .width(Fill)
                .padding(Padding {
                    top: 10.0,
                    right: 22.0,
                    bottom: 40.0,
                    left: 18.0,
                }),
        )
        .width(Fill),
    )
    .id(code_scroll_id(pane))
    .on_scroll(move |viewport| Message::Editor(EditorMsg::Scrolled(pane, viewport)))
    .direction(thin_scroll())
    .style(theme::overlay_scrollbar)
    .width(Fill)
    .height(Fill);
    // Nothing over the cells: a strip stood here with "12 cells, 5 with
    // output, python" in grey and, at its other end, the words that unfold
    // every output — now a glyph in the file's header, beside the choice
    // of cells or script ([`outputs_unfolded`]).
    let scrolled = Message::Editor(EditorMsg::ReaderScrolled(pane));
    let report =
        reader_scroll_report(app, pane, &v.abs).or_else(|| v.page.at_caret.then_some(scrolled));
    reader_scroll_asked(body, report, super::outline::asks_where(app, pane))
}

/// What the header's Expand all outputs acts on, for a notebook read as
/// its cells: whether any cell has output, and whether every such cell's
/// is unfolded already. `None` for any other file, and for a notebook read
/// as a script.
pub(crate) fn outputs_unfolded(v: &Viewer) -> Option<(bool, bool)> {
    let doc = v.notebook.as_ref().filter(|_| !v.show_source)?;
    let mut with_outputs = doc
        .cells
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.outputs.is_empty())
        .map(|(i, _)| i)
        .peekable();
    let any = with_outputs.peek().is_some();
    Some((any, any && with_outputs.all(|i| v.nb_expanded.contains(&i))))
}

fn cell_view<'a>(
    app: &'a App,
    pane: usize,
    v: &'a Viewer,
    index: usize,
    cell: &'a crate::NbCell,
    targeted: bool,
) -> Element<'a, Message> {
    let mut parts: Vec<Element<'_, Message>> = Vec::new();
    match cell.kind.as_str() {
        "code" => {
            // "In [n]" badge above the code, like Jupyter's gutter but compact.
            let badge = match cell.execution_count {
                Some(n) => format!("In [{n}]"),
                None => "In [ ]".into(),
            };
            parts.push(
                text(badge)
                    .size(ts::CAPTION)
                    .font(crate::fonts::CODE)
                    .color(theme::dim())
                    .into(),
            );
            // At the editor's size, as the code it is.
            parts.push(explain_view::code_block_at(&cell.lines, app.font_size));
        }
        _ => {
            // Markdown (and raw) cells render as a document, in a markdown
            // file's type.
            parts.push(
                Column::with_children(explain_view::render_document(app, &cell.segs))
                    .spacing(6)
                    .width(Fill)
                    .into(),
            );
        }
    }
    if !cell.outputs.is_empty() {
        let expanded = v.nb_expanded.contains(&index);
        let count = tr!("output ({n})", n = cell.outputs.len());
        // Its chevron the one every disclosure has, at the size the debug
        // panel's beside the same small words: a "▸" in the text's font
        // was a second way of drawing it.
        let chevron = if expanded {
            Glyph::ChevronDown
        } else {
            Glyph::ChevronRight
        };
        parts.push(
            button(
                row![
                    glyph::icon(chevron, theme::fg_muted(), 10.0),
                    text(count).size(ts::SMALL).color(theme::fg_muted()),
                ]
                .spacing(4)
                .align_y(iced::Center),
            )
            .style(theme::toolbar_button)
            .padding([1, 6])
            .on_press(Message::Editor(EditorMsg::NbToggleOutputs {
                pane,
                cell: index,
            }))
            .into(),
        );
        if expanded {
            for o in &cell.outputs {
                parts.push(output_view(o));
            }
        }
    }
    // A hairline ring marks the goto target cell (scroll is an estimate; the
    // ring is the precise pointer). Every cell carries the same padding so the
    // ring never shifts content — only the border color changes.
    let styled = container(Column::with_children(parts).spacing(6).width(Fill))
        .width(Fill)
        .padding(6)
        .style(move |_t: &iced::Theme| iced::widget::container::Style {
            border: iced::Border {
                color: if targeted {
                    theme::accent()
                } else {
                    iced::Color::TRANSPARENT
                },
                width: 1.0,
                radius: 6.0.into(),
            },
            ..iced::widget::container::Style::default()
        });
    styled.into()
}

/// The tallest an output's picture is drawn.
const PICTURE_H: f32 = 360.0;

pub(super) fn output_view(output: &crate::NbOutput) -> Element<'_, Message> {
    match output {
        crate::NbOutput::Text { spans, stderr } => {
            let rows: Vec<Element<'_, Message>> = spans_to_lines(spans)
                .into_iter()
                .map(|line| {
                    if line.is_empty() {
                        return text(" ").font(crate::fonts::CODE).size(ts::SMALL).into();
                    }
                    let spans: Vec<iced::widget::text::Span<'_, Message>> = line
                        .into_iter()
                        .map(|(t, color)| {
                            iced::widget::span(t)
                                .color(match color {
                                    Some(idx) => theme::ansi(idx),
                                    None if *stderr => theme::warn(),
                                    None => theme::fg(),
                                })
                                .font(crate::fonts::CODE)
                                .size(ts::SMALL)
                        })
                        .collect();
                    iced::widget::rich_text(spans)
                        .wrapping(Wrapping::None)
                        .into()
                })
                .collect();
            // Its room under the output inside what scrolls: the bar
            // along the block's foot, not across its last line.
            container(
                scrollable(
                    Column::with_children(rows)
                        .spacing(1)
                        .padding(iced::padding::bottom(6.0)),
                )
                .direction(sideways_scroll())
                .style(theme::overlay_scrollbar)
                .width(Fill),
            )
            .width(Fill)
            .padding(Padding {
                top: 6.0,
                right: 10.0,
                bottom: 0.0,
                left: 10.0,
            })
            .style(theme::editor)
            .into()
        }
        // As tall as an output's picture is at most, its shape kept; a pane
        // too narrow for that narrows it, and it is as tall as that width
        // makes it. It stood in a room that tall whatever its shape, with
        // nothing over and under it in a narrow pane.
        crate::NbOutput::Image(handle, Some(size)) => container(super::film::picture(
            handle.clone(),
            None,
            iced::Size::new(size.width * PICTURE_H / size.height, PICTURE_H),
            iced::ContentFit::Contain,
        ))
        .center_x(Fill)
        .into(),
        // One whose file does not say its size: in the room a picture has.
        crate::NbOutput::Image(handle, None) => container(
            iced::widget::image(handle.clone())
                .width(Fill)
                .height(Length::Fixed(PICTURE_H)),
        )
        .width(Fill)
        .into(),
        // At the size it gives itself, made smaller for a narrow pane or
        // for the room a picture has: as tall as it is drawn, no more.
        crate::NbOutput::Svg(handle) => container(
            iced::widget::svg(handle.clone())
                .width(Fill)
                .height(Length::Shrink),
        )
        .width(Fill)
        .max_height(PICTURE_H)
        .into(),
        crate::NbOutput::Placeholder(label) => text(format!(
            "⧉ {}",
            tr!("{output} (not rendered)", output = label)
        ))
        .size(ts::SMALL)
        .color(theme::dim())
        .into(),
    }
}

/// Split colored spans on newlines into per-line span runs (rich_text rows).
fn spans_to_lines(spans: &[(String, Option<u8>)]) -> Vec<Vec<(String, Option<u8>)>> {
    let mut lines: Vec<Vec<(String, Option<u8>)>> = vec![Vec::new()];
    for (text, color) in spans {
        let mut first = true;
        for piece in text.split('\n') {
            if !first {
                lines.push(Vec::new());
            }
            first = false;
            if !piece.is_empty() {
                lines
                    .last_mut()
                    .expect("never empty")
                    .push((piece.to_string(), *color));
            }
        }
    }
    lines
}
