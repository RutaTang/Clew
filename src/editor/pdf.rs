//! A PDF's pages as pictures, drawn by the system's own PDF renderer where
//! there is one: on macOS, Quartz — what Preview draws with. Elsewhere there
//! is none, and a PDF is shown as a file with no preview.

use std::sync::Arc;

/// A page's size in points as it is drawn: its crop box, turned as the page
/// says it is read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSize {
    pub width: f32,
    pub height: f32,
}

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

/// A PDF of pages of the given sizes in points, each with a red square at
/// its bottom left corner: one to draw in a test.
#[cfg(test)]
pub fn sample(pages: &[(u32, u32)]) -> Vec<u8> {
    let mut objects: Vec<String> = Vec::new();
    let kids: Vec<String> = (0..pages.len())
        .map(|i| format!("{} 0 R", 3 + 2 * i))
        .collect();
    objects.push("<< /Type /Catalog /Pages 2 0 R >>".into());
    objects.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.join(" "),
        pages.len()
    ));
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
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {} 0 R \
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

    use super::PageSize;

    /// Any Core Foundation object, Quartz's among them.
    type Ref = *const c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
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
    const CROP_BOX: i32 = 1;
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

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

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
