//! What a pane shows of a file that is no text: a picture, a PDF's pages,
//! or — for what Clew draws nothing of — the word for it. Held by the
//! pane's [`Viewer`](super::viewer::Viewer) beside empty text, so the file
//! has its header, its tab and its place in the trail as any other.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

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
            opens: false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Body {
    /// Its bytes are being decoded: nothing is drawn of it meanwhile.
    Reading,
    Picture(Picture),
    Pdf(Pdf),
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

/// A picture: one frame, or the frames of one that moves.
#[derive(Debug, Clone)]
pub struct Picture {
    pub frames: Arc<[Frame]>,
    /// Its size in pixels, as in its file.
    pub width: u32,
    pub height: u32,
    /// Whether any of it may be seen through.
    pub alpha: bool,
    /// Shown at its own size, where fitted to the pane it is made smaller.
    pub actual: bool,
    /// When it began to play.
    pub started: Instant,
}

/// One frame of a picture.
#[derive(Debug, Clone)]
pub struct Frame {
    pub handle: Handle,
    /// When, counted from the first frame's start, the next takes over.
    pub until: Duration,
}

impl Picture {
    pub fn new(decoded: Decoded) -> Picture {
        let mut until = Duration::ZERO;
        let frames: Vec<Frame> = decoded
            .frames
            .into_iter()
            .map(|frame| {
                until += frame.lasts;
                Frame {
                    handle: Handle::from_rgba(frame.width, frame.height, frame.pixels),
                    until,
                }
            })
            .collect();
        Picture {
            frames: frames.into(),
            width: decoded.width,
            height: decoded.height,
            alpha: decoded.alpha,
            actual: false,
            started: Instant::now(),
        }
    }

    /// Whether it moves.
    pub fn animated(&self) -> bool {
        self.frames.len() > 1
    }

    /// The frame shown `elapsed` after it began to play, over and over.
    pub fn frame_at(&self, elapsed: Duration) -> &Handle {
        let whole = self.frames.last().map_or(Duration::ZERO, |f| f.until);
        if self.frames.len() < 2 || whole.is_zero() {
            return &self.frames[0].handle;
        }
        let at = Duration::from_nanos((elapsed.as_nanos() % whole.as_nanos()) as u64);
        let index = self.frames.partition_point(|frame| frame.until <= at);
        &self.frames[index.min(self.frames.len() - 1)].handle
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

/// A picture decoded off the window's thread.
#[derive(Debug, Clone)]
pub struct Decoded {
    pub width: u32,
    pub height: u32,
    pub alpha: bool,
    pub frames: Vec<DecodedFrame>,
}

#[derive(Debug, Clone)]
pub struct DecodedFrame {
    pub width: u32,
    pub height: u32,
    /// RGBA, row by row.
    pub pixels: Vec<u8>,
    pub lasts: Duration,
}

/// The most pixels a picture is kept at: one larger is made smaller as it
/// is decoded (it is shown smaller than this in any pane).
const MAX_PIXELS: u64 = 32 * 1024 * 1024;
/// The longest side a picture is decoded at all.
const MAX_SIDE: u32 = 30_000;
/// The most memory the frames of a moving picture may take: past it, its
/// first frame is shown, still.
const MAX_FRAMES_BYTES: u64 = 256 * 1024 * 1024;
/// The most a frame of a moving picture may weigh: the renderer hands a
/// picture under 2 MB to the graphics card as it draws it, and a larger one
/// a frame or two later — nothing drawn of it meanwhile, which for a frame
/// shown a tenth of a second is a film that blinks. A larger frame is made
/// smaller, and shown at the film's own size all the same.
const MAX_FRAME_BYTES: u64 = 2 * 1024 * 1024 - 4096;
/// How long a frame that names no time, or next to none, lasts: what
/// browsers give it.
const DEFAULT_FRAME: Duration = Duration::from_millis(100);

/// `bytes` as a picture, or `None` for what is none this can decode.
pub fn decode(bytes: &[u8]) -> Option<Decoded> {
    use image::ImageDecoder as _;
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if reader.format() == Some(image::ImageFormat::Gif)
        && let Some(moving) = decode_gif(bytes)
    {
        return Some(moving);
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
    Some(Decoded {
        width,
        height,
        alpha: seen_through(&rgba),
        frames: vec![DecodedFrame {
            width: rgba.width(),
            height: rgba.height(),
            pixels: rgba.into_raw(),
            lasts: Duration::ZERO,
        }],
    })
}

/// A GIF's frames, when it has more than one and they fit in memory.
fn decode_gif(bytes: &[u8]) -> Option<Decoded> {
    use image::{AnimationDecoder as _, ImageDecoder as _};
    let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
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
    let each = kept.map_or(each, |(w, h)| u64::from(w) * u64::from(h) * 4);
    let most = (MAX_FRAMES_BYTES / each.max(1)) as usize;
    let mut frames = Vec::new();
    for frame in decoder.into_frames() {
        // A frame that cannot be read ends the film at the one before it.
        let Ok(frame) = frame else { break };
        if frames.len() == most {
            // Too long to hold: its first frame, still.
            frames.truncate(1);
            break;
        }
        let (numer, denom) = frame.delay().numer_denom_ms();
        let lasts = Duration::from_millis(u64::from(numer) / u64::from(denom.max(1)));
        let lasts = if lasts < Duration::from_millis(20) {
            DEFAULT_FRAME
        } else {
            lasts
        };
        let buffer = frame.into_buffer();
        let buffer = match kept {
            Some((w, h)) => image::imageops::thumbnail(&buffer, w, h),
            None => buffer,
        };
        frames.push(DecodedFrame {
            width: buffer.width(),
            height: buffer.height(),
            pixels: buffer.into_raw(),
            lasts,
        });
    }
    (!frames.is_empty()).then(|| Decoded {
        width,
        height,
        alpha: frames.iter().any(|frame| seen_through(&frame.pixels)),
        frames,
    })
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
        }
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
                let shade = (i * 60) as u8;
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

    #[test]
    fn a_picture_is_decoded_at_its_size_and_a_gif_as_its_frames() {
        let still = decode(&png(40, 30, [10, 20, 30, 255])).expect("a PNG");
        assert_eq!((still.width, still.height, still.frames.len()), (40, 30, 1));
        assert_eq!(&still.frames[0].pixels[..4], &[10, 20, 30, 255]);
        // Solid, whatever channels its file has; one that is seen through.
        assert!(!still.alpha);
        assert!(decode(&png(4, 4, [10, 20, 30, 128])).expect("a PNG").alpha);

        let moving = decode(&gif(8, 6, 3, 200)).expect("a GIF");
        assert_eq!((moving.width, moving.height), (8, 6));
        assert_eq!(moving.frames.len(), 3);
        assert!(
            moving
                .frames
                .iter()
                .all(|f| f.lasts == Duration::from_millis(200))
        );

        // A film of large frames keeps its size, each frame made small
        // enough to be drawn the moment it is due.
        let large = decode(&gif(1200, 900, 2, 100)).expect("a large GIF");
        assert_eq!((large.width, large.height), (1200, 900));
        assert_eq!(large.frames.len(), 2);
        for frame in &large.frames {
            assert!(
                frame.pixels.len() < 2 * 1024 * 1024,
                "{}",
                frame.pixels.len()
            );
            assert_eq!(frame.pixels.len() as u32, frame.width * frame.height * 4);
            assert!(frame.width > 800 && frame.width < 1200, "{}", frame.width);
        }

        // What is no picture is none, whatever its head says.
        assert!(decode(b"\x89PNG\r\n\x1a\nnot really").is_none());
        assert!(decode(b"").is_none());
    }

    #[test]
    fn a_moving_picture_shows_each_frame_for_its_time_and_begins_again() {
        let picture = Picture::new(decode(&gif(8, 6, 3, 200)).unwrap());
        assert!(picture.animated());
        let at = |ms: u64| {
            let shown = picture.frame_at(Duration::from_millis(ms));
            picture
                .frames
                .iter()
                .position(|f| f.handle.id() == shown.id())
                .unwrap()
        };
        assert_eq!([at(0), at(199), at(200), at(450), at(599)], [0, 0, 1, 2, 2]);
        assert_eq!([at(600), at(850), at(1250)], [0, 1, 0], "it begins again");
        // A still has the one frame at any time.
        let still = Picture::new(decode(&png(4, 4, [0, 0, 0, 255])).unwrap());
        assert!(!still.animated());
        assert_eq!(
            still.frame_at(Duration::from_secs(9)).id(),
            still.frames[0].handle.id()
        );
    }

    #[test]
    fn a_picture_is_fitted_to_its_room_and_never_enlarged() {
        let picture = Picture::new(decode(&png(400, 200, [0, 0, 0, 255])).unwrap());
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
