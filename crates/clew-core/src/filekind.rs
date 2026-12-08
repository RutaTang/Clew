//! What a file is to a pane asked to show it: text, a picture, a PDF, or
//! none of these — told where the file is read, by the server for a project
//! and by the client for a file it reads itself, so both agree.
//!
//! A click on a file always shows that file. What cannot be read as text
//! used to fail the read ("stream did not contain valid UTF-8" on the status
//! line) and leave the pane on whatever it showed before.

use std::io::Read;
use std::path::Path;

/// The largest picture read for display.
pub const MAX_PICTURE_BYTES: u64 = 32 * 1024 * 1024;
/// The largest PDF read for display.
pub const MAX_PDF_BYTES: u64 = 64 * 1024 * 1024;
/// How far into a file a NUL byte says it is no text: what git looks at.
const SNIFF_BYTES: usize = 8192;

/// A kind of file drawn rather than read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Pdf,
}

/// A file as read for display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    /// Its text. Bytes that are no UTF-8 stand as U+FFFD, as an editor
    /// shows them, and UTF-16 under a byte-order mark is read as such.
    Text(String),
    /// A picture, as its file's bytes.
    Picture(Vec<u8>),
    /// A PDF, as its file's bytes.
    Pdf(Vec<u8>),
    /// Neither text nor anything drawn: an archive, a program, a font.
    Binary,
    /// Larger than is read for display.
    TooLarge,
}

/// The kind a file's name gives it, by its extension. SVG is not here: it
/// is text, and drawn from its text.
pub fn by_name(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" | "apng" | "jpg" | "jpeg" | "jpe" | "jfif" | "gif" | "webp" | "bmp" | "ico"
        | "tif" | "tiff" | "tga" | "qoi" => Some(Kind::Picture),
        "pdf" => Some(Kind::Pdf),
        _ => None,
    }
}

/// The kind a file's first bytes give it, whatever its name: a picture
/// saved with no extension, a PDF named `.bin`.
pub fn by_magic(bytes: &[u8]) -> Option<Kind> {
    let picture = bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(&[0xff, 0xd8, 0xff])
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
        || bytes.starts_with(b"II*\0")
        || bytes.starts_with(b"MM\0*");
    if picture {
        Some(Kind::Picture)
    } else if bytes.starts_with(b"%PDF-") {
        Some(Kind::Pdf)
    } else {
        None
    }
}

/// How large a file named `path` may be and still be read for display,
/// where text is read up to `text_limit`.
pub fn limit(path: &Path, text_limit: u64) -> u64 {
    match by_name(path) {
        Some(Kind::Picture) => MAX_PICTURE_BYTES.max(text_limit),
        Some(Kind::Pdf) => MAX_PDF_BYTES.max(text_limit),
        None => text_limit,
    }
}

/// `bytes` as text, or `None` for what is no text: a NUL among its first
/// bytes. UTF-16 under a byte-order mark is decoded; anything else is read
/// as UTF-8, a byte that is none standing as U+FFFD.
pub fn text_of(bytes: &[u8]) -> Option<String> {
    let utf16 = |unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|pair| unit([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    };
    if bytes.starts_with(&[0xff, 0xfe]) {
        return Some(utf16(u16::from_le_bytes));
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
        return Some(utf16(u16::from_be_bytes));
    }
    if bytes.iter().take(SNIFF_BYTES).any(|&b| b == 0) {
        return None;
    }
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// What `bytes`, the whole of a file named `path`, are shown as. Its first
/// bytes say before its name does; a file named as a picture that reads as
/// text is text.
pub fn shown(path: &Path, bytes: Vec<u8>) -> Shown {
    match by_magic(&bytes) {
        Some(Kind::Picture) => return Shown::Picture(bytes),
        Some(Kind::Pdf) => return Shown::Pdf(bytes),
        None => {}
    }
    // Valid UTF-8 is taken as it is, without a second copy of it.
    let bytes = match String::from_utf8(bytes) {
        Ok(text) if !text.as_bytes().iter().take(SNIFF_BYTES).any(|&b| b == 0) => {
            return Shown::Text(text);
        }
        Ok(text) => text.into_bytes(),
        Err(e) => e.into_bytes(),
    };
    match (text_of(&bytes), by_name(path)) {
        (Some(text), _) => Shown::Text(text),
        (None, Some(Kind::Picture)) => Shown::Picture(bytes),
        (None, _) => Shown::Binary,
    }
}

/// Read `file`, open already and named `path`, for display: its size, and
/// what it is shown as. One read, through the cap: the size the handle
/// reports is a cheap early answer, and a file can grow while it is read.
pub fn read(
    mut file: std::fs::File,
    path: &Path,
    text_limit: u64,
) -> std::io::Result<(u64, Shown)> {
    let limit = limit(path, text_limit);
    let size = file.metadata()?.len();
    if size > limit {
        return Ok((size, Shown::TooLarge));
    }
    let mut bytes = Vec::with_capacity(size as usize);
    (&mut file).take(limit + 1).read_to_end(&mut bytes)?;
    let size = bytes.len() as u64;
    if size > limit {
        return Ok((size, Shown::TooLarge));
    }
    // Read as a picture or a PDF for its name, and neither: text is still
    // read no further than text is.
    let shown = match shown(path, bytes) {
        Shown::Text(text) if text.len() as u64 > text_limit => Shown::TooLarge,
        other => other,
    };
    Ok((size, shown))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    #[test]
    fn a_file_is_told_by_its_first_bytes_before_its_name() {
        assert_eq!(by_name(Path::new("a/Logo.PNG")), Some(Kind::Picture));
        assert_eq!(by_name(Path::new("paper.pdf")), Some(Kind::Pdf));
        assert_eq!(by_name(Path::new("icon.svg")), None);
        assert_eq!(by_name(Path::new("Makefile")), None);
        // A picture with no extension, a PDF named as something else.
        assert_eq!(
            shown(Path::new("logo"), PNG.to_vec()),
            Shown::Picture(PNG.to_vec())
        );
        assert_eq!(
            shown(Path::new("paper.bin"), b"%PDF-1.7\n".to_vec()),
            Shown::Pdf(b"%PDF-1.7\n".to_vec())
        );
        // Named as a picture and text all the same: a pointer file, a note.
        assert_eq!(
            shown(Path::new("big.png"), b"version https://git-lfs\n".to_vec()),
            Shown::Text("version https://git-lfs\n".into())
        );
        // Named as one with no first bytes this knows: left to its decoder.
        assert_eq!(
            shown(Path::new("favicon.ico"), vec![0, 0, 1, 0, 1, 0]),
            Shown::Picture(vec![0, 0, 1, 0, 1, 0])
        );
    }

    #[test]
    fn what_is_no_text_is_binary_and_odd_text_is_still_text() {
        assert_eq!(
            shown(Path::new("a.out"), vec![0x7f, b'E', b'L', b'F', 0, 0, 1]),
            Shown::Binary
        );
        // Latin-1 in a source file: read, the odd byte marked.
        assert_eq!(
            shown(Path::new("old.c"), b"// caf\xe9\n".to_vec()),
            Shown::Text("// caf\u{fffd}\n".into())
        );
        // UTF-16 under its mark, either way round.
        assert_eq!(
            shown(Path::new("a.txt"), vec![0xff, 0xfe, b'h', 0, b'i', 0]),
            Shown::Text("hi".into())
        );
        assert_eq!(
            shown(Path::new("a.txt"), vec![0xfe, 0xff, 0, b'h', 0, b'i']),
            Shown::Text("hi".into())
        );
        // Valid UTF-8 holding a NUL is no text either.
        assert_eq!(shown(Path::new("x.dat"), b"ab\0cd".to_vec()), Shown::Binary);
        assert_eq!(
            shown(Path::new("empty"), Vec::new()),
            Shown::Text(String::new())
        );
    }

    #[test]
    fn a_read_is_capped_by_what_the_file_is() {
        let dir = crate::testutil::scoped_dir("filekind-read");
        std::fs::create_dir_all(&dir).unwrap();
        let open = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            (std::fs::File::open(&path).unwrap(), path)
        };
        // Text past the text cap is too large, whatever a picture may be.
        let (file, path) = open("long.txt", &[b'a'; 65]);
        assert_eq!(read(file, &path, 64).unwrap(), (65, Shown::TooLarge));
        let (file, path) = open("short.txt", b"fn main() {}\n");
        assert_eq!(
            read(file, &path, 64).unwrap(),
            (13, Shown::Text("fn main() {}\n".into()))
        );
        // A picture is read past the text cap.
        let mut png = PNG.to_vec();
        png.resize(200, 7);
        let (file, path) = open("shot.png", &png);
        assert_eq!(read(file, &path, 64).unwrap(), (200, Shown::Picture(png)));
        // Named as a picture, and text longer than text is read.
        let (file, path) = open("notes.png", &[b'a'; 65]);
        assert_eq!(read(file, &path, 64).unwrap(), (65, Shown::TooLarge));
    }
}
