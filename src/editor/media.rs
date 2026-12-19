//! What a pane shows of a file that is no text: a picture, a PDF's pages,
//! or — for what Clew draws nothing of — the word for it. Held by the
//! pane's [`Viewer`](super::viewer::Viewer) beside empty text, so the file
//! has its header, its tab and its place in the trail as any other.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use clew_core::printed::Place;
use iced::advanced::image::Id;
use iced::widget::image::Handle;

use super::pdf::PageSize;

/// The source of [`Media::id`]: one counter for the whole process.
static IDS: AtomicU64 = AtomicU64::new(1);

/// A file that is no text, as a pane shows it.
#[derive(Debug, Clone)]
pub struct Media {
    /// Which read of the file this is: what is decoded off the window's
    /// thread comes back under it, to whichever panes still show the read.
    pub id: u64,
    /// The file's size in bytes.
    pub size: u64,
    pub body: Body,
    /// The room the pane gives it, as last measured.
    pub room: Option<iced::Size>,
    /// How far down the view was before it was sent elsewhere: told of once
    /// more meanwhile, it is not there any longer ([`Media::is_past`]).
    passed: Vec<f32>,
    /// Whether the system may be asked to open the file in its own
    /// application: on this computer, and nothing opening would run.
    pub opens: bool,
}

impl Media {
    pub fn new(size: u64, body: Body) -> Media {
        Media {
            id: IDS.fetch_add(1, Ordering::Relaxed),
            size,
            body,
            room: None,
            passed: Vec::new(),
            opens: false,
        }
    }

    /// The view, `from` down its pages, is sent to another place of them.
    pub fn sent_from(&mut self, from: f32) {
        self.passed.push(from);
    }

    /// Whether the view is told to be where it was before it was sent
    /// elsewhere, and is on its way: at `y` down its pages, as far as they go.
    pub fn is_past(&mut self, y: f32) -> bool {
        let most = match (&self.body, self.room) {
            (Body::Pdf(pdf), Some(room)) => pdf.most_scroll(room),
            _ => f32::MAX,
        };
        let past = self
            .passed
            .iter()
            .any(|from| (from.min(most) - y).abs() < 0.5);
        if !past {
            self.passed.clear();
        }
        past
    }

    /// The room the pane gives it is another: where its view is to be then,
    /// to show of a PDF's pages what it does `scroll` down them.
    pub fn resized(&mut self, room: iced::Size, scroll: f32) -> Option<f32> {
        let before = self.room.replace(room)?;
        let Body::Pdf(pdf) = &self.body else {
            return None;
        };
        if before.width == room.width || scroll <= PDF_PAD {
            return None;
        }
        let at = pdf.place_at(before.width, scroll);
        let y = pdf.y_of(room.width, at).min(pdf.most_scroll(room));
        ((y - scroll).abs() >= 0.5).then_some(y)
    }
}

#[derive(Debug, Clone)]
pub enum Body {
    /// Its bytes are being decoded: nothing is drawn of it meanwhile.
    Reading,
    Picture(Picture),
    Pdf(Pdf),
    /// Rows and columns, or JSON too long to be read as text: what it holds
    /// is the pane's ([`super::viewer::Viewer::data`]).
    Data,
    /// Nothing is drawn of it.
    Opaque(Opaque),
}

/// Why a file has no preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opaque {
    /// Neither text nor anything drawn: an archive, a program, a font.
    Binary,
    /// Larger than is read for display.
    TooLarge,
    /// A picture or a PDF that could not be drawn: damaged, of a kind not
    /// decoded here, or a PDF where the system draws none.
    Undrawn,
}

/// A picture: still, or one that moves.
#[derive(Debug, Clone)]
pub struct Picture {
    /// All there is of a still one, and the first frame of one that moves.
    pub still: Handle,
    /// What one that moves is played from.
    pub film: Option<Film>,
    /// Its size in pixels, as in its file.
    pub width: u32,
    pub height: u32,
    /// Whether any of it may be seen through.
    pub alpha: bool,
    /// Shown at its own size, where fitted to the pane it is made smaller.
    pub actual: bool,
}

impl Picture {
    /// Whether it moves.
    pub fn animated(&self) -> bool {
        self.film.is_some()
    }

    /// How much smaller than itself it is shown to fit `room`: 1 where it
    /// fits as it is. A picture is never enlarged.
    pub fn fit(&self, room: iced::Size) -> f32 {
        let across = (room.width - 2.0 * PICTURE_PAD).max(1.0) / self.width.max(1) as f32;
        let down = (room.height - 2.0 * PICTURE_PAD).max(1.0) / self.height.max(1) as f32;
        across.min(down).min(1.0)
    }
}

/// The room left round a picture.
pub const PICTURE_PAD: f32 = 24.0;

/// A GIF, by its file: its frames are read from it as it plays
/// ([`Film::play`]). All of them decoded and held was hundreds of megabytes
/// for a film of half a minute, and one past that was shown still.
#[derive(Debug, Clone)]
pub struct Film(Handle);

/// One frame of a film, and how long it is shown.
#[derive(Debug, Clone)]
pub struct Frame {
    pub handle: Handle,
    pub lasts: Duration,
}

impl Film {
    /// The film in the picture file `file`, by its first bytes: `None` for
    /// one that is no GIF. A GIF of a single frame is one too, and stays on
    /// it.
    pub fn of(file: &Handle) -> Option<Film> {
        use std::io::Read as _;
        let mut head = [0; 6];
        match file {
            Handle::Path(_, path) => std::fs::File::open(path)
                .and_then(|mut file| file.read_exact(&mut head))
                .ok()?,
            Handle::Bytes(_, bytes) => head.copy_from_slice(bytes.get(..6)?),
            Handle::Rgba { .. } => return None,
        }
        matches!(&head, b"GIF87a" | b"GIF89a").then(|| Film(file.clone()))
    }

    /// Which film it is: that of its file, as its file was read.
    pub fn id(&self) -> Id {
        self.0.id()
    }

    /// Its frames from the first, over and over, decoded on a thread of
    /// their own a frame ahead of what is taken. The thread ends with the
    /// receiver; and the receiver is closed after the last frame of a film
    /// that has fewer than two, or cannot be read.
    pub fn play(&self) -> Receiver<Frame> {
        let (send, frames) = std::sync::mpsc::sync_channel(1);
        let file = self.0.clone();
        // Where no thread can be had it stays still.
        let _ = std::thread::Builder::new()
            .name("film".into())
            .spawn(move || {
                let most = clew_core::filekind::MAX_PICTURE_BYTES;
                let bytes = match file {
                    Handle::Path(_, path) => std::fs::metadata(&path)
                        .ok()
                        .filter(|file| file.len() <= most)
                        .and_then(|_| std::fs::read(&path).ok())
                        .map(Into::into),
                    Handle::Bytes(_, bytes) => Some(bytes),
                    Handle::Rgba { .. } => None,
                };
                let Some(bytes) = bytes else { return };
                loop {
                    let mut count = 0;
                    for (frame, lasts) in gif_frames(&bytes).into_iter().flat_map(|gif| gif.frames)
                    {
                        count += 1;
                        let frame = Frame {
                            handle: handle_of(frame),
                            lasts,
                        };
                        if send.send(frame).is_err() {
                            return;
                        }
                    }
                    if count < 2 {
                        return;
                    }
                }
            });
        frames
    }
}

/// The most pixels a picture is kept at: one larger is made smaller as it
/// is decoded (it is shown smaller than this in any pane).
const MAX_PIXELS: u64 = 32 * 1024 * 1024;
/// The longest side a picture is decoded at all.
const MAX_SIDE: u32 = 30_000;
/// The most a frame of a film may weigh, a little more than a full HD
/// screen of pixels: the renderer hands a picture as large to the graphics
/// card as it draws it (`vendor/iced_wgpu`), and a larger one a frame or two
/// later — nothing drawn of it meanwhile, which for a frame shown a tenth of
/// a second is a film that blinks. A larger frame is made smaller, and shown
/// at the film's own size all the same.
const MAX_FRAME_BYTES: u64 = 8 * 1024 * 1024 - 4096;
/// How long a frame that names no time, or next to none, lasts: what
/// browsers give it.
const DEFAULT_FRAME: Duration = Duration::from_millis(100);

/// `bytes` as a picture, or `None` for what is none this can decode.
pub fn decode(bytes: &[u8]) -> Option<Picture> {
    use image::ImageDecoder as _;
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if reader.format() == Some(image::ImageFormat::Gif)
        && let Some(gif) = decode_gif(bytes)
    {
        return Some(gif);
    }
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    // A photograph taken with the camera on its side says so, and is
    // turned as its viewer would turn it.
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    let (width, height) = (picture.width(), picture.height());
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_PIXELS {
        let scale = (MAX_PIXELS as f64 / pixels as f64).sqrt();
        picture = picture.thumbnail(
            ((f64::from(width) * scale) as u32).max(1),
            ((f64::from(height) * scale) as u32).max(1),
        );
    }
    let rgba = picture.into_rgba8();
    Some(Picture {
        alpha: seen_through(&rgba),
        still: handle_of(rgba),
        film: None,
        width,
        height,
        actual: false,
    })
}

/// A GIF: its first frame, and the film where there is a second.
fn decode_gif(bytes: &[u8]) -> Option<Picture> {
    let mut gif = gif_frames(bytes)?;
    let (first, _) = gif.frames.next()?;
    let second = gif.frames.next();
    Some(Picture {
        alpha: seen_through(&first)
            || second
                .as_ref()
                .is_some_and(|(second, _)| seen_through(second)),
        still: handle_of(first),
        film: second.and_then(|_| Film::of(&Handle::from_bytes(bytes.to_vec()))),
        width: gif.width,
        height: gif.height,
        actual: false,
    })
}

/// A GIF's size, and its frames as they are asked for, each whole, at the
/// size it is kept at, with how long it lasts.
struct Gif<'a> {
    width: u32,
    height: u32,
    frames: Box<dyn Iterator<Item = (image::RgbaImage, Duration)> + 'a>,
}

/// `bytes` read as a GIF: `None` for what is none, or too large to decode.
fn gif_frames(bytes: &[u8]) -> Option<Gif<'_>> {
    use image::{AnimationDecoder as _, ImageDecoder as _};
    let mut decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    let limits = image::Limits::default();
    decoder.set_limits(limits).ok()?;
    let each = u64::from(width) * u64::from(height) * 4;
    // The size each frame is kept at: its own, or the largest that draws
    // at once.
    let kept = (each > MAX_FRAME_BYTES).then(|| {
        let scale = (MAX_FRAME_BYTES as f64 / each as f64).sqrt();
        (
            ((f64::from(width) * scale) as u32).max(1),
            ((f64::from(height) * scale) as u32).max(1),
        )
    });
    // A frame that cannot be read ends the film at the one before it.
    let frames = decoder.into_frames().map_while(Result::ok);
    let frames = frames.map(move |frame| {
        let (numer, denom) = frame.delay().numer_denom_ms();
        let lasts = Duration::from_millis(u64::from(numer) / u64::from(denom.max(1)));
        let lasts = if lasts < Duration::from_millis(20) {
            DEFAULT_FRAME
        } else {
            lasts
        };
        let frame = frame.into_buffer();
        let frame = match kept {
            Some((w, h)) => image::imageops::thumbnail(&frame, w, h),
            None => frame,
        };
        (frame, lasts)
    });
    Some(Gif {
        width,
        height,
        frames: Box::new(frames),
    })
}

/// `rgba` for the renderer to draw.
fn handle_of(rgba: image::RgbaImage) -> Handle {
    Handle::from_rgba(rgba.width(), rgba.height(), rgba.into_raw())
}

/// Whether any of `rgba`'s pixels lets what is behind it show. Asked of
/// the pixels, not of the file's format: a screenshot saved with an alpha
/// channel is as solid as a photograph.
fn seen_through(rgba: &[u8]) -> bool {
    rgba.chunks_exact(4).any(|pixel| pixel[3] != u8::MAX)
}

/// A PDF: its bytes, the sizes of its pages, and the pages drawn so far —
/// those in view and their neighbours, as the reader scrolls.
#[derive(Debug, Clone)]
pub struct Pdf {
    pub bytes: Arc<Vec<u8>>,
    pub pages: Arc<[PageSize]>,
    /// The pages drawn: each with the width in pixels it was drawn at.
    pub drawn: HashMap<usize, (u32, Handle)>,
    /// The pages being drawn, each with the width asked for.
    pub asked: HashMap<usize, u32>,
    /// What is marked on its pages.
    pub mark: Option<Mark>,
}

/// What is marked on a page of a PDF: a word, and the line it is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub page: usize,
    pub word: Place,
    pub line: Place,
}

/// The room round a PDF's pages, and between them.
pub const PDF_PAD: f32 = 24.0;
pub const PDF_GAP: f32 = 16.0;
/// How many pages beyond those in view are drawn ahead, and how many are
/// kept once scrolled past.
const PDF_AHEAD: usize = 1;
const PDF_KEPT: usize = 4;
/// A page is drawn at twice its shown width, for a screen of two pixels to
/// the point, in steps: a pane dragged wider draws its pages again only
/// when it has grown by a step.
const PDF_STEP: f32 = 256.0;
/// The room over the line of a page that is gone to, and under it, for it to
/// be in view.
const MARK_ROOM: f32 = 32.0;
/// The most a page is enlarged past its size in points: a page that fills
/// a wide window reads as a poster, half a dozen lines to the view.
pub const PDF_MAX_ZOOM: f32 = 1.25;
const PDF_MIN_PIXELS: f32 = 512.0;
const PDF_MAX_PIXELS: f32 = 3072.0;

impl Pdf {
    pub fn new(bytes: Arc<Vec<u8>>, pages: Vec<PageSize>) -> Pdf {
        Pdf {
            bytes,
            pages: pages.into(),
            drawn: HashMap::new(),
            asked: HashMap::new(),
            mark: None,
        }
    }

    /// This one, read again after `before`: each page is shown as it was
    /// drawn then until it is drawn anew, and none goes blank meanwhile.
    pub fn after(mut self, before: &Pdf) -> Pdf {
        self.drawn = before
            .drawn
            .iter()
            .filter(|&(page, _)| self.pages.get(*page) == before.pages.get(*page))
            // (Drawn at no width: drawn again at any.)
            .map(|(page, (_, handle))| (*page, (0, handle.clone())))
            .collect();
        self.mark = before.mark.filter(|mark| mark.page < self.pages.len());
        self
    }

    /// How large the pages are shown in a pane `room` wide, against their
    /// size in points: the widest fills the pane's width, up to
    /// [`PDF_MAX_ZOOM`]. One zoom for every page, so a sheet laid on its
    /// side among upright ones keeps its size beside them.
    pub fn zoom(&self, room: f32) -> f32 {
        let widest = self.pages.iter().map(|p| p.width).fold(1.0, f32::max);
        ((room - 2.0 * PDF_PAD).max(120.0) / widest).min(PDF_MAX_ZOOM)
    }

    /// The size page `index` is shown at, at `zoom`.
    pub fn page_size(&self, index: usize, zoom: f32) -> iced::Size {
        let page = self.pages[index];
        iced::Size::new((page.width * zoom).round(), (page.height * zoom).round())
    }

    /// How far down the pages the top of page `index` is, at `zoom`.
    fn top_of(&self, index: usize, zoom: f32) -> f32 {
        let above = (0..index).map(|index| self.page_size(index, zoom).height + PDF_GAP);
        PDF_PAD + above.sum::<f32>()
    }

    /// How far a pane `room` large scrolls down the pages.
    pub fn most_scroll(&self, room: iced::Size) -> f32 {
        let all = self.top_of(self.pages.len(), self.zoom(room.width));
        (all - PDF_GAP + PDF_PAD - room.height).max(0.0)
    }

    /// The page that is `y` down the pages in a pane `room` wide, and how far
    /// down that page it is, of its height.
    pub fn place_at(&self, room: f32, y: f32) -> (usize, f32) {
        let zoom = self.zoom(room);
        let mut top = PDF_PAD;
        let last = self.pages.len().saturating_sub(1);
        for index in 0..last {
            let height = self.page_size(index, zoom).height;
            if y < top + height + PDF_GAP {
                return (index, (y - top) / height);
            }
            top += height + PDF_GAP;
        }
        let height = self.page_size(last, zoom).height;
        (last, (y - top) / height)
    }

    /// How far down the pages a place of one is ([`Pdf::place_at`]).
    pub fn y_of(&self, room: f32, (page, down): (usize, f32)) -> f32 {
        let zoom = self.zoom(room);
        self.top_of(page, zoom) + down * self.page_size(page, zoom).height
    }

    /// How far down the pages a pane `room` large is to be for `page` to be at
    /// its top, with the room round it that the first one has.
    pub fn top_at(&self, page: usize, room: iced::Size) -> f32 {
        let top = self.y_of(room.width, (page, 0.0)) - PDF_PAD;
        top.clamp(0.0, self.most_scroll(room))
    }

    /// Where a pane `room` large, scrolled down by `scroll`, is to be for
    /// `mark` to be read in it: as it is, where its line is in view already,
    /// else with the line a third of the way down.
    pub fn scroll_to(&self, mark: &Mark, room: iced::Size, scroll: f32) -> f32 {
        let top = self.y_of(room.width, (mark.page, mark.line.top));
        let bottom = self.y_of(room.width, (mark.page, mark.line.bottom));
        let round = MARK_ROOM.min(room.height / 4.0);
        let in_view = top >= scroll + round && bottom <= scroll + room.height - round;
        match in_view {
            true => scroll,
            false => (top - room.height / 3.0).clamp(0.0, self.most_scroll(room)),
        }
    }

    /// The width in pixels a page shown `width` wide is drawn at.
    pub fn pixels(width: f32) -> u32 {
        ((width * 2.0 / PDF_STEP).ceil() * PDF_STEP).clamp(PDF_MIN_PIXELS, PDF_MAX_PIXELS) as u32
    }

    /// The pages any part of which is in view, in a pane `room` large
    /// scrolled down by `scroll`.
    pub fn in_view(&self, room: iced::Size, scroll: f32) -> RangeInclusive<usize> {
        let zoom = self.zoom(room.width);
        let (mut first, mut last) = (None, 0);
        let mut top = PDF_PAD;
        for index in 0..self.pages.len() {
            let bottom = top + self.page_size(index, zoom).height;
            if bottom > scroll && top < scroll + room.height {
                first.get_or_insert(index);
                last = index;
            }
            top = bottom + PDF_GAP;
        }
        let first = first.unwrap_or(0);
        first..=last.max(first)
    }

    /// The pages to draw now, each with the width in pixels to draw it at,
    /// for a pane `room` large scrolled down by `scroll` — those in view
    /// and the next, not yet drawn at that width or asked for. Pages far
    /// from view are forgotten.
    pub fn wanted(&mut self, room: iced::Size, scroll: f32) -> Vec<(usize, u32)> {
        let zoom = self.zoom(room.width);
        let view = self.in_view(room, scroll);
        let last = self.pages.len().saturating_sub(1);
        let kept = view.start().saturating_sub(PDF_KEPT)..=(view.end() + PDF_KEPT).min(last);
        self.drawn.retain(|page, _| kept.contains(page));
        self.asked.retain(|page, _| kept.contains(page));
        let ahead = view.start().saturating_sub(PDF_AHEAD)..=(view.end() + PDF_AHEAD).min(last);
        let mut wanted = Vec::new();
        for page in ahead {
            let pixels = Self::pixels(self.page_size(page, zoom).width);
            let drawn = self.drawn.get(&page).is_some_and(|(at, _)| *at == pixels);
            if !drawn && self.asked.get(&page) != Some(&pixels) {
                self.asked.insert(page, pixels);
                wanted.push((page, pixels));
            }
        }
        wanted
    }

    /// The page the reader is on, scrolled down by `scroll` in a pane
    /// `room` large: the one across the middle of the view.
    pub fn page_at(&self, room: iced::Size, scroll: f32) -> usize {
        let zoom = self.zoom(room.width);
        let middle = scroll + room.height / 2.0;
        let mut top = PDF_PAD;
        for index in 0..self.pages.len() {
            let bottom = top + self.page_size(index, zoom).height + PDF_GAP;
            if middle < bottom {
                return index;
            }
            top = bottom;
        }
        self.pages.len().saturating_sub(1)
    }
}

/// Pictures made for tests: a PNG of one colour, and a GIF of `frames`
/// frames each lasting `delay_ms`.
#[cfg(test)]
pub(crate) mod samples {
    pub(crate) fn png(width: u32, height: u32, pixel: [u8; 4]) -> Vec<u8> {
        encoded(image::DynamicImage::ImageRgba8(
            image::RgbaImage::from_pixel(width, height, image::Rgba(pixel)),
        ))
    }

    /// `picture` as a PNG file's bytes.
    pub(crate) fn encoded(picture: image::DynamicImage) -> Vec<u8> {
        let mut out = Vec::new();
        picture
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    pub(crate) fn gif(width: u16, height: u16, frames: usize, delay_ms: u32) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut out);
            for i in 0..frames {
                let shade = (i % 4 * 60) as u8;
                let buffer = image::RgbaImage::from_pixel(
                    u32::from(width),
                    u32::from(height),
                    image::Rgba([shade, 40, 200, 255]),
                );
                encoder
                    .encode_frame(image::Frame::from_parts(
                        buffer,
                        0,
                        0,
                        image::Delay::from_numer_denom_ms(delay_ms, 1),
                    ))
                    .unwrap();
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::samples::{gif, png};
    use super::*;

    /// A picture's pixels, and the size they are kept at.
    fn pixels(handle: &Handle) -> (u32, u32, &[u8]) {
        match handle {
            Handle::Rgba {
                width,
                height,
                pixels,
                ..
            } => (*width, *height, pixels),
            other => panic!("not decoded: {other:?}"),
        }
    }

    #[test]
    fn a_picture_is_decoded_at_its_size_and_a_gif_as_a_film() {
        let still = decode(&png(40, 30, [10, 20, 30, 255])).expect("a PNG");
        assert_eq!((still.width, still.height), (40, 30));
        assert!(!still.animated());
        assert_eq!(&pixels(&still.still).2[..4], &[10, 20, 30, 255]);
        // Solid, whatever channels its file has; one that is seen through.
        assert!(!still.alpha);
        assert!(decode(&png(4, 4, [10, 20, 30, 128])).expect("a PNG").alpha);

        let moving = decode(&gif(8, 6, 3, 200)).expect("a GIF");
        assert_eq!((moving.width, moving.height), (8, 6));
        assert!(moving.animated());
        // A GIF of one frame is a picture as any other.
        assert!(!decode(&gif(8, 6, 1, 200)).expect("a GIF").animated());

        // A film of frames too large to be drawn the moment each is due
        // keeps its size, each of them made small enough.
        let large = decode(&gif(2400, 1600, 2, 100)).expect("a large GIF");
        assert_eq!((large.width, large.height), (2400, 1600));
        let (width, height, rgba) = pixels(&large.still);
        assert!(rgba.len() < 8 * 1024 * 1024, "{}", rgba.len());
        assert_eq!(rgba.len() as u32, width * height * 4);
        assert!(width > 1700 && width < 2400, "{width}");

        // What is no picture is none, whatever its head says.
        assert!(decode(b"\x89PNG\r\n\x1a\nnot really").is_none());
        assert!(decode(b"GIF89a not really").is_none());
        assert!(decode(b"").is_none());
    }

    /// A film is read from its file as it is watched, each frame for its
    /// time, and begins again after the last — one of any length: past a
    /// number of frames it was shown still.
    #[test]
    fn a_film_plays_its_frames_in_order_over_and_over() {
        let shades = |film: &Film, n: usize| -> Vec<u8> {
            film.play()
                .iter()
                .take(n)
                .map(|frame| {
                    assert_eq!(frame.lasts, Duration::from_millis(200));
                    pixels(&frame.handle).2[0]
                })
                .collect()
        };
        let film = decode(&gif(8, 6, 3, 200)).unwrap().film.expect("it moves");
        let read = shades(&film, 7);
        assert!(read[0] < read[1] && read[1] < read[2], "{read:?}");
        assert_eq!(read[3..6], read[..3], "it begins again");
        assert_eq!(read[6], read[0]);

        // From a file, as a document's picture is, and a long one.
        let dir = crate::app::tests::test_dir("films");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("long.gif");
        std::fs::write(&path, gif(8, 6, 1500, 200)).unwrap();
        let film = Film::of(&Handle::from_path(&path)).expect("a GIF");
        assert_eq!(shades(&film, 1501).len(), 1501);

        // One of a single frame shows it and is over; one cut short plays
        // what it has; a file that is no GIF is no film.
        let one = Film::of(&Handle::from_bytes(gif(8, 6, 1, 200))).expect("a GIF");
        assert_eq!(one.play().iter().count(), 1);
        let whole = gif(64, 64, 3, 200);
        let cut = Film::of(&Handle::from_bytes(whole[..whole.len() - 40].to_vec()));
        assert_eq!(shades(&cut.expect("a GIF"), 4).len(), 4);
        assert!(Film::of(&Handle::from_bytes(png(4, 4, [0, 0, 0, 255]))).is_none());
        assert!(Film::of(&Handle::from_path(dir.join("none.gif"))).is_none());
        let bad = Film::of(&Handle::from_bytes(b"GIF89a not really".to_vec()));
        assert_eq!(bad.expect("by its head").play().iter().count(), 0);
    }

    #[test]
    fn a_picture_is_fitted_to_its_room_and_never_enlarged() {
        let picture = decode(&png(400, 200, [0, 0, 0, 255])).unwrap();
        let room = |w: f32, h: f32| iced::Size::new(w + 2.0 * PICTURE_PAD, h + 2.0 * PICTURE_PAD);
        assert_eq!(picture.fit(room(800.0, 600.0)), 1.0);
        assert_eq!(picture.fit(room(200.0, 600.0)), 0.5);
        assert_eq!(picture.fit(room(800.0, 50.0)), 0.25);
    }

    #[test]
    fn a_pdfs_pages_are_drawn_as_they_come_into_view() {
        let page = PageSize {
            width: 500.0,
            height: 1000.0,
        };
        let mut pdf = Pdf::new(Arc::new(Vec::new()), vec![page; 20]);
        // A pane with room for a page 500 wide shows it at its size.
        let room = iced::Size::new(500.0 + 2.0 * PDF_PAD, 800.0);
        assert_eq!(pdf.zoom(room.width), 1.0);
        assert_eq!(pdf.page_size(0, 1.0), iced::Size::new(500.0, 1000.0));
        assert_eq!(Pdf::pixels(500.0), 1024);
        assert_eq!(pdf.in_view(room, 0.0), 0..=0);
        // The first page in view, and the next drawn ahead.
        assert_eq!(pdf.wanted(room, 0.0), vec![(0, 1024), (1, 1024)]);
        // Asked for already: not asked for twice.
        assert!(pdf.wanted(room, 0.0).is_empty());
        // Scrolled to where pages 5 and 6 meet.
        let scroll = PDF_PAD + 5.0 * (1000.0 + PDF_GAP) + 600.0;
        assert_eq!(pdf.in_view(room, scroll), 5..=6);
        assert_eq!(pdf.page_at(room, scroll), 5);
        assert_eq!(
            pdf.wanted(room, scroll),
            vec![(4, 1024), (5, 1024), (6, 1024), (7, 1024)]
        );
        // The first pages, far behind now, are forgotten.
        assert!(!pdf.asked.contains_key(&0));
        // A pane grown by a step draws its pages again, wider.
        let wider = iced::Size::new(700.0 + 2.0 * PDF_PAD, 800.0);
        assert_eq!(pdf.zoom(wider.width), PDF_MAX_ZOOM);
        assert_eq!(pdf.page_size(0, PDF_MAX_ZOOM).width, 625.0);
        assert_eq!(Pdf::pixels(625.0), 1280);
        assert!(pdf.wanted(wider, 0.0).contains(&(0, 1280)));
        // In a window far wider than a page, a page is not a poster.
        assert_eq!(pdf.zoom(3000.0), PDF_MAX_ZOOM);
        // A sheet on its side among upright ones: one zoom for all, the
        // widest filling the pane.
        let mixed = Pdf::new(
            Arc::new(Vec::new()),
            vec![
                page,
                PageSize {
                    width: 1000.0,
                    height: 500.0,
                },
            ],
        );
        assert_eq!(mixed.zoom(room.width), 0.5);
        assert_eq!(mixed.page_size(0, 0.5), iced::Size::new(250.0, 500.0));
        assert_eq!(mixed.page_size(1, 0.5), iced::Size::new(500.0, 250.0));
    }
}
