//! What a file is to a pane asked to show it: text, a picture, a PDF, rows
//! and columns, or none of these — told where the file is read, by the
//! server for a project and by the client for a file it reads itself, so
//! both agree.
//!
//! A click on a file always shows that file. What cannot be read as text
//! used to fail the read ("stream did not contain valid UTF-8" on the status
//! line) and leave the pane on whatever it showed before.

use std::io::{Read, Seek};
use std::path::Path;

use crate::jsontree::{is_json, is_json_lines};
use crate::tables::{Table, delimited, parquet, workbook};

/// The largest picture read for display.
pub const MAX_PICTURE_BYTES: u64 = 32 * 1024 * 1024;
/// The largest PDF read for display.
pub const MAX_PDF_BYTES: u64 = 64 * 1024 * 1024;
/// The largest JSON read for display, and how much of a longer file of
/// rows or of one value a line is.
pub const MAX_DATA_BYTES: u64 = 32 * 1024 * 1024;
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
    /// Rows and columns: a workbook's sheets, a Parquet file's rows, or
    /// those of a file of values longer than text is read.
    Tables(Vec<Table>),
    /// JSON longer than text is read: all of it, or — a file of one value a
    /// line — its first lines.
    Json { text: String, whole: bool },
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
    if let Some(shown) = read_tables(&mut file, path)? {
        return Ok((size, shown));
    }
    if size > limit {
        return Ok((size, read_long(&mut file, path, size)?));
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

/// `file` as the tables it holds, where it is a workbook or a Parquet file
/// — read where it stands in the file, whatever the file's size. `None`,
/// and the file at its start again, where it is neither.
fn read_tables(file: &mut std::fs::File, path: &Path) -> std::io::Result<Option<Shown>> {
    let mut magic = Vec::new();
    file.by_ref().take(4).read_to_end(&mut magic)?;
    file.rewind()?;
    // A Parquet file says what it is; a zip is a workbook by its name. One
    // that says so and cannot be read is no text either.
    let tables = if magic == b"PAR1" {
        parquet::read(file).map(|table| vec![table])
    } else if magic == b"PK\x03\x04" && workbook::is_workbook(path) {
        workbook::read(std::io::BufReader::new(&*file))
    } else {
        return Ok(None);
    };
    Ok(Some(tables.map_or(Shown::Binary, Shown::Tables)))
}

/// `file`, longer than text is read: rows and lines of JSON by their first,
/// JSON whole up to [`MAX_DATA_BYTES`], and else no more than its size.
fn read_long(file: &mut std::fs::File, path: &Path, size: u64) -> std::io::Result<Shown> {
    let in_rows = delimited::is_delimited(path);
    let in_lines = is_json_lines(path);
    let whole = size <= MAX_DATA_BYTES;
    if !(in_rows || in_lines || whole && is_json(path)) {
        return Ok(Shown::TooLarge);
    }
    let mut bytes = Vec::with_capacity(size.min(MAX_DATA_BYTES) as usize);
    file.by_ref().take(MAX_DATA_BYTES).read_to_end(&mut bytes)?;
    if !whole {
        // Cut where a line ends: no character, and no row, is cut in two.
        // (A row that goes on over the next line is left out by its reader.)
        let Some(end) = bytes.iter().rposition(|&b| b == b'\n') else {
            return Ok(Shown::TooLarge);
        };
        bytes.truncate(end + 1);
    }
    let Some(text) = text_of(&bytes) else {
        return Ok(Shown::Binary);
    };
    Ok(match in_rows {
        true => Shown::Tables(vec![delimited::read(path, &text, whole).table]),
        false => Shown::Json { text, whole },
    })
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

    /// What `bytes`, saved as `name`, are shown as where text is read up to
    /// 100 bytes.
    fn read_saved(name: &str, bytes: &[u8]) -> (u64, Shown) {
        let dir = crate::testutil::TempDir::new("filekind-data");
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        read(std::fs::File::open(&path).unwrap(), &path, 100).unwrap()
    }

    #[test]
    fn data_longer_than_text_is_read_by_its_rows() {
        let rows = "id,name\n".to_string() + &"1,Ada\n".repeat(50);
        let (size, shown) = read_saved("people.csv", rows.as_bytes());
        let Shown::Tables(tables) = shown else {
            panic!("{shown:?}");
        };
        assert_eq!(size, rows.len() as u64);
        assert_eq!((tables[0].row_count(), tables[0].whole), (51, true));
        // Short, it is the text it is: the reader has both.
        assert!(matches!(
            read_saved("people.csv", b"id,name\n1,Ada\n").1,
            Shown::Text(_)
        ));
        let lines = "{\"a\": 1}\n".repeat(50);
        for name in ["log.jsonl", "log.json"] {
            let (_, shown) = read_saved(name, lines.as_bytes());
            assert_eq!(
                shown,
                Shown::Json {
                    text: lines.clone(),
                    whole: true
                }
            );
        }
        // Any other text is no more than too large; and bytes by a data
        // file's name are no text.
        assert_eq!(read_saved("notes.txt", rows.as_bytes()).1, Shown::TooLarge);
        assert_eq!(read_saved("a.csv", &[0; 200]).1, Shown::Binary);
    }

    #[test]
    fn a_parquet_file_is_told_by_its_first_bytes() {
        let file = include_bytes!("../tests/fixtures/parquet/zstd.parquet");
        for name in ["a.parquet", "part-00000"] {
            let (size, shown) = read_saved(name, file);
            assert!(matches!(&shown, Shown::Tables(t) if t[0].row_count() == 40));
            assert_eq!(size, file.len() as u64);
        }
        // One that says it is and cannot be read, and a workbook by name
        // that is words: no preview, and its words.
        assert_eq!(
            read_saved("a.parquet", b"PAR1 and no more").1,
            Shown::Binary
        );
        assert_eq!(
            read_saved("a.xlsx", b"PK\x03\x04 and no more").1,
            Shown::Binary
        );
        assert_eq!(
            read_saved("a.xlsx", b"a\tb\n").1,
            Shown::Text("a\tb\n".into())
        );
    }
}
