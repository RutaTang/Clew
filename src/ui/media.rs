//! A pane showing a file that is no text ([`crate::editor::media`]): a
//! picture fitted to the pane, a PDF's pages down it, or — for what Clew
//! draws nothing of — the word for it.

use super::*;
use crate::editor::media::{Body, Media, Opaque, PDF_GAP, PDF_PAD, PICTURE_PAD, Pdf, Picture};
use iced::widget::{canvas, image, responsive};
use iced::{Color, Theme};

/// The pane of a file that is no text. Its room is measured as it is shown
/// and whenever it changes ([`EditorMsg::MediaRoom`]): a PDF's pages are
/// laid out in it, and drawn as wide as it shows them.
pub(crate) fn media_pane<'a>(
    app: &'a App,
    pane: usize,
    v: &'a Viewer,
    media: &'a Media,
) -> Element<'a, Message> {
    let body: Element<'a, Message> = match &media.body {
        // Decoded in a moment: nothing stands in for it meanwhile.
        Body::Reading | Body::Data => space().width(Fill).height(Fill).into(),
        Body::Opaque(why) => empty_state(Glyph::File, no_preview(*why), "", None),
        Body::Picture(shown) => picture(pane, shown),
        Body::Pdf(pdf) => pdf_pages(app, pane, v, media, pdf),
    };
    let measure = move |room: iced::Size| Message::Editor(EditorMsg::MediaRoom { pane, room });
    let body = iced::widget::sensor(container(body).width(Fill).height(Fill))
        .on_show(measure)
        .on_resize(measure);
    mouse_area(body)
        .on_press(Message::Editor(EditorMsg::PaneFocused(pane)))
        .into()
}

/// What stands in a file's place when nothing is drawn of it.
pub(crate) fn no_preview(why: Opaque) -> &'static str {
    match why {
        Opaque::Binary | Opaque::Undrawn => tr!("No Preview"),
        Opaque::TooLarge => tr!("File Too Large"),
    }
}

/// A picture in the middle of its pane: made smaller to fit, never
/// enlarged. One made smaller is pressed to be seen at its own size, in a
/// view that scrolls, and pressed again to be fitted.
fn picture<'a>(pane: usize, shown: &'a Picture) -> Element<'a, Message> {
    responsive(move |room| {
        let fit = shown.fit(room);
        let scale = if shown.actual { 1.0 } else { fit };
        let width = (shown.width as f32 * scale).round().max(1.0);
        let height = (shown.height as f32 * scale).round().max(1.0);
        let drawn = super::film::picture(
            shown.still.clone(),
            shown.film.clone(),
            iced::Size::new(width, height),
            iced::ContentFit::Fill,
        );
        // What can be seen through stands on a chequered ground, as
        // picture editors show it: black marks on nothing were lost on a
        // dark sheet, white ones on a light.
        let drawn: Element<'a, Message> = if shown.alpha {
            stack![
                canvas(Chequer)
                    .width(Length::Fixed(width))
                    .height(Length::Fixed(height)),
                drawn
            ]
            .into()
        } else {
            drawn
        };
        // Pressed only where a press changes what is seen.
        let drawn: Element<'a, Message> = if fit < 1.0 {
            mouse_area(drawn)
                .on_press(Message::Editor(EditorMsg::PictureZoom(pane)))
                .interaction(if shown.actual {
                    iced::mouse::Interaction::ZoomOut
                } else {
                    iced::mouse::Interaction::ZoomIn
                })
                .into()
        } else {
            drawn
        };
        if shown.actual && fit < 1.0 {
            scrollable(
                container(drawn)
                    .width((width + 2.0 * PICTURE_PAD).max(room.width))
                    .height((height + 2.0 * PICTURE_PAD).max(room.height))
                    .center(Fill),
            )
            .id(code_scroll_id(pane))
            .direction(both_scroll())
            .style(theme::overlay_scrollbar)
            .width(Fill)
            .height(Fill)
            .into()
        } else {
            container(drawn).center(Fill).into()
        }
    })
    .into()
}

/// The chequered ground under a picture that can be seen through.
struct Chequer;

/// A square of the ground, in points.
const CHEQUER: f32 = 8.0;

/// The ground as drawn, kept until its size or the theme changes.
#[derive(Default)]
struct ChequerDrawn {
    cache: canvas::Cache,
    light: std::cell::Cell<Option<bool>>,
}

impl canvas::Program<Message> for Chequer {
    type State = ChequerDrawn;

    fn draw(
        &self,
        state: &ChequerDrawn,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let light = theme::is_light();
        if state.light.replace(Some(light)) != Some(light) {
            state.cache.clear();
        }
        let (ground, square) = if light {
            (Color::WHITE, Color::from_rgb8(0xe4, 0xe4, 0xe8))
        } else {
            (
                Color::from_rgb8(0x3a, 0x3a, 0x40),
                Color::from_rgb8(0x2c, 0x2c, 0x31),
            )
        };
        vec![state.cache.draw(renderer, bounds.size(), |frame| {
            let size = frame.size();
            frame.fill_rectangle(iced::Point::ORIGIN, size, ground);
            let across = (size.width / CHEQUER).ceil() as usize;
            let down = (size.height / CHEQUER).ceil() as usize;
            for row in 0..down {
                for column in (row % 2..across).step_by(2) {
                    let at = iced::Point::new(column as f32 * CHEQUER, row as f32 * CHEQUER);
                    // The last squares end with the picture.
                    let side = iced::Size::new(
                        CHEQUER.min(size.width - at.x),
                        CHEQUER.min(size.height - at.y),
                    );
                    frame.fill_rectangle(at, side, square);
                }
            }
        })]
    }
}

/// A PDF's pages down the pane, as wide as the pane has room for up to
/// half again their size, on paper: the pages in view are drawn ([`App::draw_pdf_pages`]), and one
/// not yet drawn is its paper.
fn pdf_pages<'a>(
    app: &'a App,
    pane: usize,
    v: &'a Viewer,
    media: &'a Media,
    pdf: &'a Pdf,
) -> Element<'a, Message> {
    // Laid out for the room measured: none before it is.
    let Some(room) = media.room else {
        return space().width(Fill).height(Fill).into();
    };
    let zoom = pdf.zoom(room.width);
    let pages = (0..pdf.pages.len()).map(|index| {
        let iced::Size { width, height } = pdf.page_size(index, zoom);
        let page: Element<'a, Message> = match pdf.drawn.get(&index) {
            Some((_, drawn)) => image(drawn.clone())
                .width(width)
                .height(height)
                .content_fit(iced::ContentFit::Fill)
                .into(),
            None => space().width(width).height(height).into(),
        };
        container(page)
            .width(width)
            .height(height)
            .style(paper)
            .into()
    });
    let pages = reader_scroll(
        scrollable(
            container(
                Column::with_children(pages)
                    .spacing(PDF_GAP)
                    .align_x(iced::Center),
            )
            .padding(PDF_PAD)
            .center_x(Fill),
        )
        .id(code_scroll_id(pane))
        .on_scroll(move |viewport| Message::Editor(EditorMsg::Scrolled(pane, viewport)))
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .width(Fill)
        .height(Fill),
        reader_scroll_report(app, pane, &v.abs),
    );
    container(pages).width(Fill).height(Fill).style(desk).into()
}

/// What a PDF's pages lie on: the window's own ground, a shade off the
/// sheet's, so that a white page ends somewhere on a light sheet too.
fn desk(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(theme::bg_panel().into()),
        ..Default::default()
    }
}

/// A PDF's page before it is drawn, and under it once it is: white, in
/// either theme, with a line around it.
fn paper(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Color::WHITE.into()),
        border: iced::Border {
            color: theme::border(),
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

/// What the status bar says of a file that is no text: a picture's size in
/// pixels, the page of a PDF the reader is on, and the file's size.
pub(crate) fn facts(v: &Viewer, media: &Media) -> Vec<String> {
    let mut facts = Vec::new();
    match &media.body {
        Body::Picture(shown) => facts.push(format!("{} × {}", shown.width, shown.height)),
        Body::Pdf(pdf) => {
            let page = media.room.map_or(0, |room| pdf.page_at(room, v.scroll_y));
            facts.push(tr!(
                "Page {page} of {pages}",
                page = page + 1,
                pages = pdf.pages.len()
            ));
        }
        Body::Reading | Body::Data | Body::Opaque(_) => {}
    }
    facts.push(super::explain_view::human_size(media.size));
    facts
}
