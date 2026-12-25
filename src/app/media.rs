//! A file that is no text, shown in a pane all the same: a picture, a PDF's
//! pages, or the word for what Clew draws nothing of
//! ([`crate::editor::media`]). A click on such a file failed its read, said
//! so on the status line, and left the pane on what it showed before.

use clew_protocol::FileBody;
use iced::widget::image::Handle;

use crate::app::prelude::*;
use crate::editor::data::Data;
use crate::editor::media::{Body, Media, Opaque, Pdf, Picture};
use crate::editor::pdf::{self, PageSize};
use crate::*;

/// A file as the client reads it itself (`load_file`), where no server
/// reads it: its text, or what else it is.
#[derive(Debug, Clone)]
pub enum Loaded {
    Text(String),
    Data { size: u64, body: FileBody },
}

impl From<String> for Loaded {
    fn from(text: String) -> Loaded {
        Loaded::Text(text)
    }
}

impl From<&str> for Loaded {
    fn from(text: &str) -> Loaded {
        Loaded::Text(text.to_string())
    }
}

/// The tables `body` is, taken out of it.
fn tables_of(body: &mut FileBody) -> Option<Data> {
    match body {
        FileBody::Tables(sheets) => Some(Data::of_tables(std::mem::take(sheets))),
        _ => None,
    }
}

/// `v`'s file holds `data`: where it held some before, the reader is where
/// they were in it.
fn take_data(v: &mut Viewer, mut data: Data) {
    if let Some(was) = &v.data {
        data.carry(was);
    }
    v.data = Some(data);
}

impl App {
    /// What `abs`, read as `body`, is shown as, and the task that decodes
    /// it — with whether the system may be asked to open it in its own
    /// application.
    fn media_of(&self, abs: &Path, size: u64, body: FileBody) -> (Media, Task<Message>) {
        let (mut media, decode) = self.media_decoding(abs, size, body);
        media.opens = !self.connection.is_remote() && crate::app::content::opens_in_its_app(abs);
        (media, decode)
    }

    /// What `body` is shown as, and the task that decodes it: a picture's
    /// pixels and a PDF's pages are read off this thread, and nothing is
    /// drawn of the file meanwhile.
    fn media_decoding(&self, abs: &Path, size: u64, body: FileBody) -> (Media, Task<Message>) {
        match body {
            // What they hold goes to the pane as it is.
            FileBody::Tables(_) => (Media::new(size, Body::Data), Task::none()),
            FileBody::Json { text, whole } => {
                let media = Media::new(size, Body::Reading);
                let id = media.id;
                let path = abs.to_path_buf();
                let task = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            Data::of_json(&path, Arc::new(text), whole).map(Box::new)
                        })
                        .await
                        .ok()
                        .flatten()
                    },
                    move |data| Message::Editor(EditorMsg::DataRead { id, data }),
                );
                (media, task)
            }
            FileBody::Binary => (Media::new(size, Body::Opaque(Opaque::Binary)), Task::none()),
            FileBody::TooLarge => (
                Media::new(size, Body::Opaque(Opaque::TooLarge)),
                Task::none(),
            ),
            FileBody::Picture { bytes } => {
                let media = Media::new(size, Body::Reading);
                let id = media.id;
                let task = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || crate::editor::media::decode(&bytes))
                            .await
                            .ok()
                            .flatten()
                    },
                    move |picture| Message::Editor(EditorMsg::PictureDecoded { id, picture }),
                );
                (media, task)
            }
            FileBody::Pdf { bytes } => {
                let media = Media::new(size, Body::Reading);
                let id = media.id;
                let bytes = Arc::new(bytes);
                let task = Task::perform(
                    async move {
                        let read = bytes.clone();
                        let pages = tokio::task::spawn_blocking(move || pdf::pages(&read))
                            .await
                            .ok()
                            .flatten();
                        (bytes, pages)
                    },
                    move |(bytes, pages)| {
                        Message::Editor(EditorMsg::PdfOpened { id, bytes, pages })
                    },
                );
                (media, task)
            }
        }
    }

    /// Show `abs`, a file that is no text, in `pane`: the open's last step,
    /// as `apply_file_content` is a text file's.
    pub(crate) fn apply_file_data(
        &mut self,
        pane: usize,
        abs: PathBuf,
        size: u64,
        mut body: FileBody,
    ) -> Task<Message> {
        // Opening a file leaves the doc page (and the overview/stats homes).
        self.proj.docs.page = None;
        // Back again (restored, or made anew): in the trail again.
        self.proj.gone_files.remove(&abs);
        let rel = self.rel_of(&abs);
        let old_viewport = self
            .proj
            .panes
            .get(pane)
            .and_then(|s| s.as_ref())
            .map(|v| (v.viewport_h, v.viewport_measured, v.bounds_h));
        let mut v = Viewer::new(abs.clone(), rel, None, Arc::new(String::new()), Vec::new());
        if let Some((h, measured, bounds)) = old_viewport {
            v.viewport_h = h;
            v.viewport_measured = measured;
            v.bounds_h = bounds;
        }
        // The file's own place: the margin follows it as any file's.
        v.caret = Some((0, 0));
        v.data = tables_of(&mut body);
        let (media, decode) = self.media_of(&abs, size, body);
        v.media = Some(media);
        self.take_form(&mut v);
        self.status.clear();
        // What a run made, to be shown beside its source: the other half is
        // opened as it is here — opened before, it stood empty.
        if pane == 1 && !self.proj.split {
            self.proj.split = true;
            self.forget_gutter_tip(None);
        }
        // The pane's document is being replaced: any hover in flight is
        // about the file that was there.
        self.invalidate_hover();
        self.forget_gutter_tip(Some(pane));
        self.keep_place_for(pane, &abs);
        self.proj.panes[pane] = Some(v);
        let scroll = self.opened_at(pane, None, 0.0);
        // What the History view waited for this file to open for — its
        // Diff, a commit of it — is nothing a file that is no text has.
        self.forget_history_open(&abs);
        self.follow_caret(Task::batch([decode, scroll]))
    }

    /// `abs`, shown in some pane as no text, read again after it changed on
    /// disk: every pane showing it draws the new file where it stood — at
    /// its scroll, and a picture at the size it was looked at.
    pub(crate) fn refresh_file_data(
        &mut self,
        abs: &Path,
        size: u64,
        mut body: FileBody,
    ) -> Task<Message> {
        if !self.proj.panes.iter().flatten().any(|v| v.abs == abs) {
            return Task::none();
        }
        self.back_again(abs);
        let data = tables_of(&mut body);
        let follow = self.logs_followed(abs);
        let (media, decode) = self.media_of(abs, size, body);
        for v in self.proj.panes.iter_mut().flatten() {
            if v.abs != abs {
                continue;
            }
            // Text until now: its lines go with it.
            if v.media.is_none() {
                v.reload(Arc::new(String::new()), Vec::new());
                v.symbols.clear();
                v.git = None;
            }
            let room = v.media.as_ref().and_then(|m| m.room);
            if let Some(data) = &data {
                take_data(v, data.clone());
            } else if !matches!(media.body, Body::Reading) {
                v.data = None;
            }
            // What is on screen stays until the new file is decoded: a
            // picture written again and again by a script did not blink.
            match (&mut v.media, &media.body) {
                (Some(shown), Body::Reading) if !matches!(shown.body, Body::Opaque(_)) => {
                    shown.id = media.id;
                    shown.size = media.size;
                    shown.opens = media.opens;
                }
                (shown, _) => {
                    let mut new = media.clone();
                    new.room = room;
                    *shown = Some(new);
                }
            }
        }
        Task::batch([decode, self.follow_logs(&follow)])
    }

    /// JSON too long to be read on this thread, read: shown in every pane
    /// that waits for it, as it was looked at before it changed.
    pub(crate) fn on_data_read(&mut self, id: u64, data: Option<Box<Data>>) -> Task<Message> {
        let form = data
            .as_ref()
            .and_then(|data| self.data_forms.get(&data.origin).copied());
        for v in self.proj.panes.iter_mut().flatten() {
            let Some(media) = v.media.as_mut().filter(|media| media.id == id) else {
                continue;
            };
            match &data {
                Some(data) => {
                    media.body = Body::Data;
                    let mut data = (**data).clone();
                    if let Some(form) = form.filter(|&form| data.has(form)) {
                        data.form = match form {
                            crate::editor::data::Form::Source => data.form,
                            form => form,
                        };
                    }
                    take_data(v, data);
                }
                // As long as this, and none of it JSON: nothing to show.
                None => {
                    media.body = Body::Opaque(Opaque::TooLarge);
                    v.data = None;
                }
            }
        }
        self.fit_data();
        Task::none()
    }

    /// A picture's pixels, decoded: shown in every pane that waits for
    /// them. `None` is a file that is no picture after all.
    pub(crate) fn on_picture_decoded(&mut self, id: u64, picture: Option<Picture>) {
        for media in self.media_of_read(id) {
            media.body = match &picture {
                Some(picture) => {
                    // Looked at its own size before it changed: still.
                    let actual = matches!(&media.body, Body::Picture(was) if was.actual);
                    Body::Picture(Picture {
                        actual,
                        ..picture.clone()
                    })
                }
                None => Body::Opaque(Opaque::Undrawn),
            };
        }
    }

    /// A PDF's pages, measured: laid out in every pane that waits for
    /// them, those in view drawn. `None` is a PDF that cannot be drawn.
    pub(crate) fn on_pdf_opened(
        &mut self,
        id: u64,
        bytes: Arc<Vec<u8>>,
        pages: Option<Vec<PageSize>>,
    ) -> Task<Message> {
        for media in self.media_of_read(id) {
            let drawn = match &mut media.body {
                Body::Pdf(before) => Some(before),
                _ => None,
            };
            match (&pages, drawn) {
                (Some(pages), before) => {
                    let new = Pdf::new(bytes.clone(), pages.clone());
                    media.body = Body::Pdf(match before {
                        Some(before) => new.after(before),
                        None => new,
                    });
                }
                // Read while the program that makes it was writing it: as
                // it was, until it is whole.
                (None, Some(before)) => before.asked.clear(),
                (None, None) => media.body = Body::Opaque(Opaque::Undrawn),
            }
        }
        self.draw_pdf_pages()
    }

    /// Draw the pages of every PDF on screen that are in view and not yet
    /// drawn, off this thread. Called whenever what is in view may have
    /// changed: the PDF opened, its pane scrolled or took a new size.
    pub(crate) fn draw_pdf_pages(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        for v in self.proj.panes.iter_mut().flatten() {
            let scroll = v.scroll_y;
            let Some(media) = v.media.as_mut() else {
                continue;
            };
            let (Some(room), Body::Pdf(pdf)) = (media.room, &mut media.body) else {
                continue;
            };
            let id = media.id;
            for (page, pixels) in pdf.wanted(room, scroll) {
                let bytes = pdf.bytes.clone();
                tasks.push(Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            pdf::draw(&bytes, page, pixels)
                                .map(|(w, h, rgba)| Handle::from_rgba(w, h, rgba))
                        })
                        .await
                        .ok()
                        .flatten()
                    },
                    move |drawn| {
                        Message::Editor(EditorMsg::PdfPageDrawn {
                            id,
                            page,
                            pixels,
                            drawn,
                        })
                    },
                ));
            }
        }
        Task::batch(tasks)
    }

    /// A page of a PDF, drawn `pixels` wide: shown in the panes that asked
    /// for it at that width. A page that could not be drawn stays paper.
    pub(crate) fn on_pdf_page_drawn(
        &mut self,
        id: u64,
        page: usize,
        pixels: u32,
        drawn: Option<Handle>,
    ) {
        for media in self.media_of_read(id) {
            let Body::Pdf(pdf) = &mut media.body else {
                continue;
            };
            if pdf.asked.get(&page) != Some(&pixels) {
                continue;
            }
            pdf.asked.remove(&page);
            if let Some(handle) = &drawn {
                pdf.drawn.insert(page, (pixels, handle.clone()));
            }
        }
    }

    /// The room `pane` gives what it shows in the code's place, measured. A
    /// PDF stays at what was read of it: its pages are as wide as the room,
    /// and as many points down them is another page in a narrower one.
    pub(crate) fn on_media_room(&mut self, pane: usize, room: Size) -> Task<Message> {
        let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) else {
            return Task::none();
        };
        let scroll = v.scroll_y;
        let Some(media) = v.media.as_mut().filter(|media| media.room != Some(room)) else {
            return Task::none();
        };
        match media.resized(room, scroll) {
            Some(y) => self.scroll_pdf(pane, y),
            None => self.draw_pdf_pages(),
        }
    }

    /// A press on the picture in `pane`: at its own size, or fitted to the
    /// pane again.
    pub(crate) fn on_picture_zoom(&mut self, pane: usize) -> Task<Message> {
        if let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut)
            && let Some(Media {
                body: Body::Picture(picture),
                ..
            }) = v.media.as_mut()
        {
            picture.actual = !picture.actual;
            v.scroll_x = 0.0;
            v.scroll_y = 0.0;
        }
        if pane == 0 || self.proj.split {
            self.proj.active = pane;
        }
        Task::none()
    }

    /// The panes' media that came of read `id`: one, or the two halves of
    /// a split showing the same file.
    fn media_of_read(&mut self, id: u64) -> impl Iterator<Item = &mut Media> {
        self.proj
            .panes
            .iter_mut()
            .flatten()
            .filter_map(|v| v.media.as_mut())
            .filter(move |media| media.id == id)
    }
}
