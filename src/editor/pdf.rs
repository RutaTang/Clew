//! A PDF's pages as pictures, drawn by the system's own PDF renderer where
//! there is one: on macOS, Quartz — what Preview draws with — and the words
//! on them, which PDFKit reads. Elsewhere there is none, and a PDF is shown
//! as a file with no preview.

use std::sync::Arc;

use clew_core::printed::Print;

/// A page's size in points as it is drawn: its crop box, turned as the page
/// says it is read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSize {
    pub width: f32,
    pub height: f32,
}

/// Whether the system has a renderer Clew draws a PDF with.
pub const DRAWN: bool = cfg!(target_os = "macos");

/// The sizes of the pages of the PDF `bytes`, or `None` for what cannot be
/// drawn here: no PDF, one locked with a password, one with no page, or
/// any PDF where the system has no renderer.
pub fn pages(bytes: &Arc<Vec<u8>>) -> Option<Vec<PageSize>> {
    #[cfg(target_os = "macos")]
    {
        quartz::pages(bytes)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = bytes;
        None
    }
}

/// Page `index` (0-based) of the PDF `bytes`, `width` pixels wide, on white:
/// its width and height in pixels, and its pixels as RGBA.
pub fn draw(bytes: &Arc<Vec<u8>>, index: usize, width: u32) -> Option<(u32, u32, Vec<u8>)> {
    #[cfg(target_os = "macos")]
    {
        quartz::draw(bytes, index, width)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (bytes, index, width);
        None
    }
}

/// The words of the PDF `bytes` in the order they are read, each with its
/// place: what the files it was made of are looked up in. `None` where there
/// are none — its pages are pictures — and where [`pages`] gives none.
pub fn words(bytes: &Arc<Vec<u8>>) -> Option<Print> {
    #[cfg(target_os = "macos")]
    {
        pdfkit::words(bytes)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = bytes;
        None
    }
}

/// A PDF of pages of the given sizes in points, each with a red square at
/// its bottom left corner: one to draw in a test.
#[cfg(test)]
pub fn sample(pages: &[(u32, u32)]) -> Vec<u8> {
    let mut sheets = Vec::new();
    for (i, (w, h)) in pages.iter().enumerate() {
        let side = w.min(h) / 2;
        let mut content = format!("1 0 0 rg 0 0 {side} {side} re f");
        // A page large enough to be one of a document's reads as one: a
        // heading, and lines of grey under it.
        if *h >= 400 {
            content.push_str(&format!(
                "\n0.1 g BT /F1 26 Tf 72 {} Td (Page {} of {}) Tj ET\n0.82 g",
                h - 96,
                i + 1,
                pages.len()
            ));
            for line in 0..14 {
                let long = if line % 5 == 4 { w / 3 } else { w - 144 };
                content.push_str(&format!("\n72 {} {long} 9 re f", h - 150 - 26 * line));
            }
        }
        sheets.push((format!("/MediaBox [0 0 {w} {h}]"), content));
    }
    document(&sheets)
}

/// A PDF of letter paper with `pages` written on it: the lines of each down
/// its page, a heading for one that begins with `#`.
#[cfg(all(test, target_os = "macos"))]
pub fn written(pages: &[&str]) -> Vec<u8> {
    let sheets: Vec<(String, String)> = pages
        .iter()
        .map(|text| ("/MediaBox [0 0 612 792]".into(), lines(text, 72, 700)))
        .collect();
    document(&sheets)
}

/// What sets `text` line by line, the first from (`x`, `y`) on.
#[cfg(all(test, target_os = "macos"))]
fn lines(text: &str, x: i32, mut y: i32) -> String {
    let mut out = String::from("0.1 g");
    for line in text.lines() {
        let (size, line) = match line.strip_prefix("# ") {
            Some(title) => (20, title),
            None => (11, line),
        };
        let line = line.replace('\\', "\\\\").replace('(', "\\(");
        let line = line.replace(')', "\\)");
        out.push_str(&format!("\nBT /F1 {size} Tf {x} {y} Td ({line}) Tj ET"));
        y -= size + 6;
    }
    out
}

/// A PDF of `sheets`: what each page says of itself, and what draws it.
#[cfg(test)]
fn document(sheets: &[(String, String)]) -> Vec<u8> {
    let kids: Vec<String> = (0..sheets.len())
        .map(|i| format!("{} 0 R", 3 + 2 * i))
        .collect();
    let mut objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            sheets.len()
        ),
    ];
    for (i, (page, content)) in sheets.iter().enumerate() {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R {page} /Contents {} 0 R \
             /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 \
             /BaseFont /Helvetica >> >> >> >>",
            4 + 2 * i
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ));
    }
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{object}\nendobj\n", i + 1));
    }
    let xref = out.len();
    out.push_str(&format!("xref\n0 {}\n", objects.len() + 1));
    out.push_str("0000000000 65535 f \n");
    for offset in offsets {
        out.push_str(&format!("{offset:010} 00000 n \n"));
    }
    out.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    ));
    out.into_bytes()
}

#[cfg(target_os = "macos")]
mod quartz {
    use std::ffi::c_void;
    use std::sync::Arc;

    use objc2::encode::{Encode, Encoding};

    use super::PageSize;

    /// Any Core Foundation object, Quartz's among them.
    type Ref = *const c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) struct CGPoint {
        pub x: f64,
        pub y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) struct CGSize {
        pub width: f64,
        pub height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) struct CGRect {
        pub origin: CGPoint,
        pub size: CGSize,
    }

    // SAFETY: laid out as C lays them out, of the fields the system's own
    // have, and called what those are.
    unsafe impl Encode for CGPoint {
        const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
    }

    // SAFETY: as above.
    unsafe impl Encode for CGSize {
        const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
    }

    // SAFETY: as above.
    unsafe impl Encode for CGRect {
        const ENCODING: Encoding =
            Encoding::Struct("CGRect", &[CGPoint::ENCODING, CGSize::ENCODING]);
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGAffineTransform {
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        tx: f64,
        ty: f64,
    }

    /// `kCGPDFCropBox`: what of a page is shown.
    pub(super) const CROP_BOX: i32 = 1;
    /// `kCGImageAlphaPremultipliedLast`: bytes in the order R, G, B, A.
    const RGBA: u32 = 1;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: Ref);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGDataProviderCreateWithData(
            info: *mut c_void,
            data: *const c_void,
            size: usize,
            release: Option<unsafe extern "C" fn(*mut c_void, *const c_void, usize)>,
        ) -> Ref;
        fn CGPDFDocumentCreateWithProvider(provider: Ref) -> Ref;
        fn CGPDFDocumentIsUnlocked(document: Ref) -> bool;
        fn CGPDFDocumentGetNumberOfPages(document: Ref) -> usize;
        fn CGPDFDocumentGetPage(document: Ref, number: usize) -> Ref;
        fn CGPDFPageGetBoxRect(page: Ref, which: i32) -> CGRect;
        fn CGPDFPageGetRotationAngle(page: Ref) -> i32;
        fn CGPDFPageGetDrawingTransform(
            page: Ref,
            which: i32,
            rect: CGRect,
            rotate: i32,
            preserve_aspect_ratio: bool,
        ) -> CGAffineTransform;
        fn CGColorSpaceCreateDeviceRGB() -> Ref;
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: Ref,
            bitmap_info: u32,
        ) -> Ref;
        fn CGContextSetRGBFillColor(context: Ref, red: f64, green: f64, blue: f64, alpha: f64);
        fn CGContextFillRect(context: Ref, rect: CGRect);
        fn CGContextScaleCTM(context: Ref, sx: f64, sy: f64);
        fn CGContextConcatCTM(context: Ref, transform: CGAffineTransform);
        fn CGContextDrawPDFPage(context: Ref, page: Ref);
    }

    /// An object this owns one reference to, released when it goes.
    struct Owned(Ref);

    impl Owned {
        fn new(object: Ref) -> Option<Owned> {
            // Made only for an object: one of null, dropped, released it.
            (!object.is_null()).then(|| Owned(object))
        }
    }

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: a live object, and the one reference this holds to it.
            unsafe { CFRelease(self.0) }
        }
    }

    /// Called by Quartz when it is done with a provider's bytes.
    unsafe extern "C" fn release_bytes(info: *mut c_void, _data: *const c_void, _size: usize) {
        // SAFETY: `info` is the `Arc` handed over in `open`, given back once.
        drop(unsafe { Arc::from_raw(info as *const Vec<u8>) });
    }

    /// `bytes` as a PDF that can be drawn. The document holds the bytes for
    /// as long as Quartz keeps anything of it.
    fn open(bytes: &Arc<Vec<u8>>) -> Option<Owned> {
        let held = Arc::into_raw(bytes.clone());
        // SAFETY: the pointer and length are those of the `Vec` the `Arc`
        // handed over as `info` keeps alive until `release_bytes` runs,
        // which Quartz calls exactly once — at once, should it make no
        // provider.
        let provider = Owned::new(unsafe {
            CGDataProviderCreateWithData(
                held as *mut c_void,
                bytes.as_ptr() as *const c_void,
                bytes.len(),
                Some(release_bytes),
            )
        })?;
        // SAFETY: a live provider; the document takes its own reference.
        let document = Owned::new(unsafe { CGPDFDocumentCreateWithProvider(provider.0) })?;
        // SAFETY: a live document.
        unsafe { CGPDFDocumentIsUnlocked(document.0) }.then_some(document)
    }

    /// Page `index` of `document`, with the part of it shown and its size as
    /// read. The page belongs to the document: it is not released.
    fn page(document: &Owned, index: usize) -> Option<(Ref, PageSize)> {
        // SAFETY: a live document; pages are numbered from one, and a
        // number past the last gives null.
        let page = unsafe { CGPDFDocumentGetPage(document.0, index + 1) };
        if page.is_null() {
            return None;
        }
        // SAFETY: a live page of a live document.
        let (rect, turned) = unsafe {
            (
                CGPDFPageGetBoxRect(page, CROP_BOX),
                CGPDFPageGetRotationAngle(page),
            )
        };
        let (width, height) = match turned.rem_euclid(180) {
            90 => (rect.size.height, rect.size.width),
            _ => (rect.size.width, rect.size.height),
        };
        let real = width.is_finite() && height.is_finite() && width >= 1.0 && height >= 1.0;
        real.then_some((
            page,
            PageSize {
                width: width as f32,
                height: height as f32,
            },
        ))
    }

    pub(super) fn pages(bytes: &Arc<Vec<u8>>) -> Option<Vec<PageSize>> {
        let document = open(bytes)?;
        // SAFETY: a live document.
        let count = unsafe { CGPDFDocumentGetNumberOfPages(document.0) };
        let sizes: Vec<PageSize> = (0..count)
            // A page that cannot be read keeps its place, at the size of
            // the page before it: the pages after it keep their numbers.
            .scan(None, |last: &mut Option<PageSize>, index| {
                let size = page(&document, index).map(|(_, size)| size).or(*last);
                *last = size;
                Some(size)
            })
            .map(|size| {
                size.unwrap_or(PageSize {
                    width: 612.0,
                    height: 792.0,
                })
            })
            .collect();
        (!sizes.is_empty()).then_some(sizes)
    }

    pub(super) fn draw(
        bytes: &Arc<Vec<u8>>,
        index: usize,
        width: u32,
    ) -> Option<(u32, u32, Vec<u8>)> {
        let document = open(bytes)?;
        let (page, size) = page(&document, index)?;
        let scale = f64::from(width) / f64::from(size.width);
        let height = (f64::from(size.height) * scale).round().max(1.0) as u32;
        // More than a page is ever drawn at: a width asked for by mistake.
        if width == 0 || u64::from(width) * u64::from(height) > 64 * 1024 * 1024 {
            return None;
        }
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        // SAFETY: no arguments; null is checked for.
        let space = Owned::new(unsafe { CGColorSpaceCreateDeviceRGB() })?;
        // SAFETY: `pixels` is `height` rows of `width * 4` bytes, and
        // outlives the context, which is dropped before it is returned.
        let context = Owned::new(unsafe {
            CGBitmapContextCreate(
                pixels.as_mut_ptr() as *mut c_void,
                width as usize,
                height as usize,
                8,
                width as usize * 4,
                space.0,
                RGBA,
            )
        })?;
        let whole = |width: f64, height: f64| CGRect {
            origin: CGPoint { x: 0.0, y: 0.0 },
            size: CGSize { width, height },
        };
        // SAFETY: a live context and a live page of a live document, each
        // used on this thread alone.
        unsafe {
            // Paper: a page says nothing of what it is printed on.
            CGContextSetRGBFillColor(context.0, 1.0, 1.0, 1.0, 1.0);
            CGContextFillRect(context.0, whole(f64::from(width), f64::from(height)));
            // The page's own transform turns it upright and moves its
            // shown part to the origin, and never enlarges: the scale is
            // set first.
            CGContextScaleCTM(context.0, scale, scale);
            CGContextConcatCTM(
                context.0,
                CGPDFPageGetDrawingTransform(
                    page,
                    CROP_BOX,
                    whole(f64::from(size.width), f64::from(size.height)),
                    0,
                    true,
                ),
            );
            CGContextDrawPDFPage(context.0, page);
        }
        drop(context);
        Some((width, height, pixels))
    }
}

/// PDFKit, which tells a page's words from where their letters stand: a PDF
/// has no words, only letters at places, many a one with no space between
/// two words. Loaded when it is first asked: few read a PDF with its source.
#[cfg(target_os = "macos")]
mod pdfkit {
    use std::sync::Arc;

    use clew_core::printed::{Place, Print, Word};
    use objc2::encode::{Encode, Encoding};
    use objc2::rc::{Allocated, Retained, autoreleasepool};
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{class, msg_send};
    use objc2_foundation::{NSBundle, NSString};

    use super::quartz::{CGRect, CROP_BOX};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSRange {
        location: usize,
        length: usize,
    }

    // SAFETY: laid out as C lays it out, of the fields the system's own has,
    // and called what that is.
    unsafe impl Encode for NSRange {
        const ENCODING: Encoding =
            Encoding::Struct("_NSRange", &[usize::ENCODING, usize::ENCODING]);
    }

    fn document_class() -> Option<&'static AnyClass> {
        let there = || AnyClass::get(c"PDFDocument");
        there().or_else(|| {
            // (In a system a few years old it is a part of another.)
            for name in ["PDFKit", "Quartz"] {
                let path = format!("/System/Library/Frameworks/{name}.framework");
                let framework = NSBundle::bundleWithPath(&NSString::from_str(&path));
                // SAFETY: a framework of the system's own.
                if framework.is_some_and(|framework| unsafe { framework.load() }) {
                    break;
                }
            }
            there()
        })
    }

    pub(super) fn words(bytes: &Arc<Vec<u8>>) -> Option<Print> {
        let class = document_class()?;
        let words = autoreleasepool(|_| read(class, bytes))?;
        (!words.is_empty())
            .then(|| Print::new(words.iter().map(|(word, text)| (*word, text.as_str()))))
    }

    /// The words of every page. The document is made, read and let go here,
    /// on one thread: PDFKit's are not for two at once.
    fn read(class: &AnyClass, bytes: &[u8]) -> Option<Vec<(Word, String)>> {
        // SAFETY: the bytes are copied, as many as there are; the document
        // keeps the copy for itself. Each message is one its object takes,
        // with arguments and an answer of the types it is declared with.
        let document: Retained<AnyObject> = unsafe {
            let data: Retained<AnyObject> = msg_send![
                class!(NSData),
                dataWithBytes: bytes.as_ptr().cast::<std::ffi::c_void>(),
                length: bytes.len()
            ];
            let document: Allocated<AnyObject> = msg_send![class, alloc];
            let document: Option<Retained<AnyObject>> = msg_send![document, initWithData: &*data];
            document?
        };
        // SAFETY: as above.
        let (locked, count): (bool, usize) = unsafe {
            (
                msg_send![&*document, isLocked],
                msg_send![&*document, pageCount],
            )
        };
        let mut out = Vec::new();
        for index in (0..count).filter(|_| !locked) {
            autoreleasepool(|_| {
                // SAFETY: as above; the page is one of those there are.
                let page: Option<Retained<AnyObject>> =
                    unsafe { msg_send![&*document, pageAtIndex: index] };
                if let Some(page) = page {
                    read_page(&page, index as u32, &mut out);
                }
            });
        }
        Some(out)
    }

    fn read_page(page: &AnyObject, index: u32, out: &mut Vec<(Word, String)>) {
        // SAFETY: `page` is a `PDFPage`; each message is one it takes, with
        // arguments and an answer of the types it is declared with.
        let (text, shown, turned): (Option<Retained<NSString>>, CGRect, isize) = unsafe {
            (
                msg_send![page, string],
                msg_send![page, boundsForBox: CROP_BOX as isize],
                msg_send![page, rotation],
            )
        };
        let Some(text) = text.map(|text| text.to_string()) else {
            return;
        };
        for (text, range) in parts(&text) {
            // SAFETY: as above, and of a `PDFSelection`; the range is within
            // the page's own text, of which `text` is a part.
            let bounds: Option<CGRect> = unsafe {
                let selection: Option<Retained<AnyObject>> =
                    msg_send![page, selectionForRange: range];
                selection.map(|selection| msg_send![&*selection, boundsForPage: page])
            };
            if let Some(place) = bounds.and_then(|bounds| place(bounds, shown, turned)) {
                out.push((Word { page: index, place }, text.to_string()));
            }
        }
    }

    /// The words of a page's text, each with its letters' numbers in it, as
    /// the system counts them. An ideogram is a word itself.
    fn parts(text: &str) -> Vec<(&str, NSRange)> {
        let is_space = |c: char| c.is_whitespace() || c.is_control();
        let is_word = |c: char| {
            matches!(c, '\u{3040}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7AF}'
                | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{3FFFF}')
        };
        let mut out = Vec::new();
        // The word being read: where it begins in `text`, and by the count.
        let mut word: Option<(usize, usize)> = None;
        let mut count = 0;
        let mut end = |word: &mut Option<(usize, usize)>, at: usize, count: usize| {
            if let Some((begun, location)) = word.take() {
                let length = count - location;
                out.push((&text[begun..at], NSRange { location, length }));
            }
        };
        for (at, c) in text.char_indices() {
            if is_space(c) || is_word(c) {
                end(&mut word, at, count);
            }
            if !is_space(c) && word.is_none() {
                word = Some((at, count));
            }
            count += c.len_utf16();
            if is_word(c) {
                end(&mut word, at + c.len_utf8(), count);
            }
        }
        end(&mut word, text.len(), count);
        out
    }

    /// Where `bounds` is on the page as it is read, of which `shown` is what
    /// is seen before it is turned, clockwise, by `turned` degrees.
    fn place(bounds: CGRect, shown: CGRect, turned: isize) -> Option<Place> {
        let across = |x: f64| ((x - shown.origin.x) / shown.size.width) as f32;
        let up = |y: f64| ((y - shown.origin.y) / shown.size.height) as f32;
        let (left, right) = (
            across(bounds.origin.x),
            across(bounds.origin.x + bounds.size.width),
        );
        let (bottom, top) = (
            up(bounds.origin.y),
            up(bounds.origin.y + bounds.size.height),
        );
        let place = match turned.rem_euclid(360) {
            90 => Place {
                left: bottom,
                top: left,
                right: top,
                bottom: right,
            },
            180 => Place {
                left: 1.0 - right,
                top: bottom,
                right: 1.0 - left,
                bottom: top,
            },
            270 => Place {
                left: 1.0 - top,
                top: 1.0 - right,
                right: 1.0 - bottom,
                bottom: 1.0 - left,
            },
            _ => Place {
                left,
                top: 1.0 - top,
                right,
                bottom: 1.0 - bottom,
            },
        };
        // (What lies outside of what is shown is not on the page.)
        let on_it = place.right > place.left
            && place.bottom > place.top
            && place.right > 0.0
            && place.left < 1.0
            && place.bottom > 0.0
            && place.top < 1.0;
        on_it.then_some(place)
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// A page's words, and where each is: where it is drawn, however the page
    /// is cut and turned.
    #[test]
    fn a_pages_words_are_where_they_are_drawn() {
        let text = lines("One two\nthree", 150, 300);
        let sheet = |said: &str| (said.to_string(), text.clone());
        let bytes = Arc::new(document(&[
            sheet("/MediaBox [0 0 400 400]"),
            sheet("/MediaBox [0 0 400 400] /CropBox [100 200 400 350]"),
            sheet("/MediaBox [0 0 400 500] /Rotate 90"),
            sheet("/MediaBox [0 0 400 500] /Rotate 180"),
            sheet("/MediaBox [0 0 400 500] /CropBox [100 200 400 350] /Rotate 270"),
        ]));
        let print = words(&bytes).expect("words");
        assert_eq!(print.words().len(), 15);
        for page in 0..5 {
            let words: Vec<_> = print.words()[page * 3..page * 3 + 3].to_vec();
            assert!(words.iter().all(|word| word.page == page as u32));
            let (width, height, pixels) = draw(&bytes, page, 800).expect("a page");
            // What is dark of it, and what of that is in a word's place.
            let (mut dark, mut within) = (0, [0; 3]);
            for (i, pixel) in pixels.chunks_exact(4).enumerate() {
                if pixel[0] > 128 {
                    continue;
                }
                dark += 1;
                let x = (i % width as usize) as f32 / width as f32;
                let y = (i / width as usize) as f32 / height as f32;
                for (word, within) in words.iter().zip(&mut within) {
                    let place = word.place;
                    let there = (place.left..=place.right).contains(&x)
                        && (place.top..=place.bottom).contains(&y);
                    *within += usize::from(there);
                }
            }
            assert!(dark > 100, "{page}: {dark}");
            assert!(within.iter().all(|&n| n > 20), "{page}: {within:?}");
            let all: usize = within.iter().sum();
            assert!(all as f32 > dark as f32 * 0.97, "{page}: {all} of {dark}");
        }
    }

    /// A PDF with no text on it — pages that were scanned — has no words, and
    /// neither has what is none.
    #[test]
    fn a_page_with_no_text_has_no_words() {
        assert!(words(&Arc::new(sample(&[(200, 100)]))).is_none());
        assert!(words(&Arc::new(b"not a pdf".to_vec())).is_none());
        assert!(words(&Arc::new(written(&["A word."]))).is_some());
    }

    #[test]
    fn a_pdfs_pages_are_measured_and_drawn_upright_on_white() {
        let bytes = Arc::new(sample(&[(200, 100), (100, 300)]));
        let sizes = pages(&bytes).expect("a PDF");
        assert_eq!(
            sizes,
            vec![
                PageSize {
                    width: 200.0,
                    height: 100.0
                },
                PageSize {
                    width: 100.0,
                    height: 300.0
                },
            ]
        );
        // Twice its size in points: 400 by 200 pixels.
        let (width, height, pixels) = draw(&bytes, 0, 400).expect("page 1");
        assert_eq!((width, height), (400, 200));
        let at = |x: usize, y: usize| {
            let i = (y * width as usize + x) * 4;
            [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
        };
        // The red square stands at the page's bottom left, 50 points a
        // side: the picture's rows run from the page's top.
        assert_eq!(at(50, 150), [255, 0, 0, 255], "the square");
        assert_eq!(at(50, 50), [255, 255, 255, 255], "above it, paper");
        assert_eq!(at(300, 150), [255, 255, 255, 255], "beside it, paper");
        // The second page, at its own shape.
        let (width, height, _) = draw(&bytes, 1, 100).expect("page 2");
        assert_eq!((width, height), (100, 300));
        assert!(draw(&bytes, 2, 100).is_none(), "a page past the last");
        // What is no PDF is none.
        assert!(pages(&Arc::new(b"not a pdf".to_vec())).is_none());
    }
}
