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

use crate::conftree::{is_toml, is_yaml};
use crate::jsontree::{is_json, is_json_lines};
use crate::tables::archive::{self, Packing};
use crate::tables::{Holds, Sheets, Table, delimited, model, parquet, sqlite, workbook};
use crate::{lockfiles, logs, maps};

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
    /// Rows and columns: a workbook's sheets, a database's tables, the
    /// files of an archive — or the rows of a file of values longer than
    /// text is read.
    Tables(Sheets),
    /// JSON and its like longer than text is read: all of it, or — a file
    /// of one value a line — its first lines.
    Json { text: String, whole: bool },
    /// Neither text nor anything drawn: a program, a font.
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

/// `file` as the tables it holds, where it is a workbook, a database, an
/// archive, a model — read where it stands in the file, whatever the file's
/// size. `None`, and the file at its start again, where it is none.
fn read_tables(file: &mut std::fs::File, path: &Path) -> std::io::Result<Option<Shown>> {
    let mut magic = Vec::new();
    file.by_ref().take(512).read_to_end(&mut magic)?;
    file.rewind()?;
    if let Some(shown) = tables_in(&mut *file, path, &magic, true) {
        return Ok(Some(shown));
    }
    file.rewind()?;
    if let Some(shown) = read_packed(&mut *file, path, &magic) {
        return Ok(Some(shown));
    }
    file.rewind()?;
    Ok(None)
}

/// What says what it is by how it begins, or — a model — by its name. A
/// file says the first before the second; one that says so and cannot be
/// read is no text either. `on_disk`: it is at `path`, and not taken out of
/// what it was packed in.
fn tables_in(
    mut file: impl Read + Seek,
    path: &Path,
    magic: &[u8],
    on_disk: bool,
) -> Option<Shown> {
    let of = |holds: Holds, sheets: Option<Vec<Table>>| {
        sheets.map_or(Shown::Binary, |s| Shown::Tables(Sheets::of(holds, s)))
    };
    if magic.starts_with(b"PAR1") {
        let table = parquet::read(&mut file);
        return Some(of(Holds::Rows, table.map(|table| vec![table])));
    }
    if magic.starts_with(sqlite::MAGIC) {
        let database = sqlite::read(file, on_disk.then_some(path));
        return Some(database.map_or(Shown::Binary, |database| {
            Shown::Tables(Sheets {
                holds: Holds::Database,
                sheets: database.tables,
                map: database.map,
            })
        }));
    }
    let zipped = magic.starts_with(b"PK\x03\x04") || magic.starts_with(b"PK\x05\x06");
    if zipped && workbook::is_workbook(path) {
        return Some(of(
            Holds::Rows,
            workbook::read(std::io::BufReader::new(file)),
        ));
    }
    let named = path.extension().and_then(|ext| ext.to_str());
    let named = named.is_some_and(|ext| {
        ["onnx", "safetensors"]
            .iter()
            .any(|of| ext.eq_ignore_ascii_case(of))
    });
    let says = magic.starts_with(b"GGUF") || magic.starts_with(b"\x93NUMPY");
    if zipped || says || named && !magic.is_empty() {
        match model::read(&mut file, path, magic) {
            Some(model) => {
                return Some(Shown::Tables(Sheets {
                    holds: Holds::Model,
                    sheets: model.tables,
                    map: model.map,
                }));
            }
            None if says => return Some(Shown::Binary),
            // Named as one and text all the same: a pointer file.
            None if !zipped => return None,
            None => file.rewind().ok()?,
        }
    }
    if zipped {
        let files = archive::read_zip(file);
        return Some(of(Holds::Archive, files.map(|files| vec![files])));
    }
    if archive::is_tar(magic) {
        let files = archive::read_tar(file);
        return Some(of(Holds::Archive, files.map(|files| vec![files])));
    }
    None
}

/// `file`, packed: the files of a tar, or the one file it is, as that is
/// shown.
fn read_packed(file: &mut std::fs::File, path: &Path, magic: &[u8]) -> Option<Shown> {
    let packing = Packing::of(magic)?;
    let inner = archive::inner_name(path);
    let mut unpacked = archive::unpacked(file, packing)?;
    let mut head = Vec::new();
    unpacked.by_ref().take(512).read_to_end(&mut head).ok()?;
    if head.is_empty() && inner.is_none() {
        return None;
    }
    let mut unpacked = std::io::Cursor::new(head.clone()).chain(unpacked);
    if archive::is_tar(&head) {
        let files = archive::read_tar(unpacked)?;
        return Some(Shown::Tables(Sheets::of(Holds::Archive, vec![files])));
    }
    let path = inner.unwrap_or(path.to_path_buf());
    let mut bytes = Vec::new();
    let most = limit(&path, MAX_DATA_BYTES);
    unpacked
        .by_ref()
        .take(most + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let whole = bytes.len() as u64 <= most;
    bytes.truncate(most as usize);
    if let Some(shown) = tables_in(std::io::Cursor::new(&bytes), &path, &head, false) {
        return Some(shown);
    }
    const TEXT: usize = 4 * 1024 * 1024;
    if whole && (bytes.len() <= TEXT || by_name(&path).is_some()) {
        return Some(shown(&path, bytes));
    }
    Some(match is_long(&path, whole) {
        Some(long) => long_text(bytes, &path, long, whole, 0, 0),
        None => Shown::TooLarge,
    })
}

/// What a file longer than text is read is read as, by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Long {
    Rows,
    Values,
    Log,
    Sql,
}

fn is_long(path: &Path, whole: bool) -> Option<Long> {
    if delimited::is_delimited(path) {
        return Some(Long::Rows);
    }
    if logs::is_log(path) {
        return Some(Long::Log);
    }
    if is_json_lines(path) {
        return Some(Long::Values);
    }
    let values = is_json(path) || is_yaml(path) || is_toml(path) || lockfiles::is_lock(path);
    if values && whole {
        return Some(Long::Values);
    }
    // A dump: the tables it makes come before the rows of most.
    is_sql(path).then_some(Long::Sql)
}

/// Whether `path` names a file of SQL.
pub fn is_sql(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ["sql", "ddl"].iter().any(|of| ext.eq_ignore_ascii_case(of)))
}

/// `file`, longer than text is read: rows and lines of JSON by their first,
/// a log by its last, JSON and its like whole up to [`MAX_DATA_BYTES`] —
/// and else no more than its size.
fn read_long(file: &mut std::fs::File, path: &Path, size: u64) -> std::io::Result<Shown> {
    let whole = size <= MAX_DATA_BYTES;
    let Some(long) = is_long(path, whole) else {
        return Ok(Shown::TooLarge);
    };
    // The lines of a log that are not read, counted all the same: each of
    // the others is numbered as it is in the file.
    let mut before = 0;
    if long == Long::Log && !whole {
        let skipped = size - MAX_DATA_BYTES;
        let mut left = file.by_ref().take(skipped);
        let mut some = vec![0; 1 << 20];
        loop {
            let read = left.read(&mut some)?;
            if read == 0 {
                break;
            }
            before += some[..read].iter().filter(|&&b| b == b'\n').count();
        }
    }
    let mut bytes = Vec::with_capacity(size.min(MAX_DATA_BYTES) as usize);
    file.by_ref().take(MAX_DATA_BYTES).read_to_end(&mut bytes)?;
    if long == Long::Log && !whole {
        // From where a line begins.
        let Some(end) = bytes.iter().position(|&b| b == b'\n') else {
            return Ok(Shown::TooLarge);
        };
        bytes.drain(..=end);
        before += 1;
        let total = before + bytes.iter().filter(|&&b| b == b'\n').count();
        return Ok(long_text(bytes, path, long, true, before, total));
    }
    Ok(long_text(bytes, path, long, whole, 0, 0))
}

/// `bytes`, text longer than is shown as that, as what it is: the `whole`
/// of it, or its first part; of a log, its lines after the first `before`
/// of `total`.
fn long_text(
    mut bytes: Vec<u8>,
    path: &Path,
    long: Long,
    whole: bool,
    before: usize,
    total: usize,
) -> Shown {
    if !whole {
        // Cut where a line ends: no character, and no row, is cut in two.
        // (A row that goes on over the next line is left out by its reader.)
        let Some(end) = bytes.iter().rposition(|&b| b == b'\n') else {
            return Shown::TooLarge;
        };
        bytes.truncate(end + 1);
    }
    let Some(text) = text_of(&bytes) else {
        return Shown::Binary;
    };
    match long {
        Long::Rows => {
            let table = delimited::read(path, &text, whole).table;
            Shown::Tables(Sheets::of(Holds::Rows, vec![table]))
        }
        Long::Values => Shown::Json { text, whole },
        Long::Log => {
            let mut tables = logs::read_end(&text, before, total).tables();
            if !whole {
                tables[0].whole = false;
            }
            Shown::Tables(Sheets::of(Holds::Log, tables))
        }
        Long::Sql => match maps::sql::of_text(&text) {
            Some(map) => Shown::Tables(Sheets {
                holds: Holds::Sql,
                sheets: Vec::new(),
                map: Some(map),
            }),
            None => Shown::TooLarge,
        },
    }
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
        let Shown::Tables(Sheets { sheets: tables, .. }) = shown else {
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
            assert!(matches!(&shown, Shown::Tables(t) if t.sheets[0].row_count() == 40));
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

    /// `bytes`, packed as gzip packs them.
    fn gzip(bytes: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut out = flate2::write::GzEncoder::new(Vec::new(), Default::default());
        out.write_all(bytes).unwrap();
        out.finish().unwrap()
    }

    fn sheets_of(name: &str, bytes: &[u8]) -> Sheets {
        match read_saved(name, bytes).1 {
            Shown::Tables(sheets) => sheets,
            other => panic!("{name}: {other:?}"),
        }
    }

    #[test]
    fn each_kind_of_file_is_told_by_what_is_in_it() {
        let of = |folder: &str, name: &str| {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
            std::fs::read(root.join(folder).join(name)).unwrap()
        };
        let database = of("sqlite", "shop.db");
        for name in ["shop.db", "cache"] {
            let sheets = sheets_of(name, &database);
            assert_eq!((sheets.holds, sheets.sheets.len()), (Holds::Database, 4));
            assert!(sheets.map.is_some());
        }
        for (name, as_name) in [
            ("net.onnx", "net.onnx"),
            ("small.safetensors", "small.safetensors"),
            ("grid.npy", "grid"),
            ("several.npz", "several.npz"),
            ("checkpoint.pt", "pytorch_model.bin"),
        ] {
            let sheets = sheets_of(as_name, &of("models", name));
            assert_eq!(sheets.holds, Holds::Model, "{name}");
        }
        // A zip of anything else is its files, and so is a tar, packed.
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("a.txt", options).unwrap();
        let zip = zip.finish().unwrap().into_inner();
        for name in ["a.zip", "a.jar", "a"] {
            assert_eq!(sheets_of(name, &zip).holds, Holds::Archive, "{name}");
        }
        let mut tar = tar::Builder::new(Vec::new());
        let mut head = tar::Header::new_gnu();
        head.set_size(2);
        head.set_cksum();
        tar.append_data(&mut head, "a.txt", &b"hi"[..]).unwrap();
        let tar = tar.into_inner().unwrap();
        for bytes in [tar.clone(), gzip(&tar)] {
            assert_eq!(sheets_of("a.tgz", &bytes).holds, Holds::Archive);
        }
        // Named as a model, and a pointer to one.
        assert_eq!(
            read_saved("a.onnx", b"version https://git-lfs\n").1,
            Shown::Text("version https://git-lfs\n".into())
        );
    }

    #[test]
    fn a_file_packed_alone_is_shown_as_what_it_is() {
        assert_eq!(
            read_saved("a.txt.gz", &gzip(b"hello\n")).1,
            Shown::Text("hello\n".into())
        );
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let database = std::fs::read(root.join("sqlite/shop.db")).unwrap();
        let sheets = sheets_of("shop.db.gz", &gzip(&database));
        assert_eq!(sheets.holds, Holds::Database);
        assert_eq!(read_saved("a.out.gz", &gzip(&[0; 50])).1, Shown::Binary);
        // Cut short, and text that begins as one packed does.
        assert_eq!(read_saved("a.gz", &[0x1f, 0x8b, 8, 0]).1, Shown::Binary);
        assert_eq!(
            read_saved("a.txt", b"BZh is a name\n").1,
            Shown::Text("BZh is a name\n".into())
        );
    }

    #[test]
    fn a_log_longer_than_text_is_read_and_a_dump_for_its_tables() {
        let line = "2024-01-02 10:11:12 ERROR it broke\n";
        let sheets = sheets_of("app.log", line.repeat(10).as_bytes());
        assert_eq!((sheets.holds, sheets.sheets.len()), (Holds::Log, 2));
        assert_eq!(sheets.sheets[0].row_count(), 10);
        assert!(sheets.sheets[0].whole);
        // With nothing to tell its lines by, they are rows all the same.
        let sheets = sheets_of("app.log", "just words\n".repeat(20).as_bytes());
        assert_eq!(sheets.sheets[0].column_count(), 1);
        let dump = format!(
            "CREATE TABLE a (id int primary key);\n{}",
            "INSERT INTO a VALUES (1);\n".repeat(10)
        );
        let sheets = sheets_of("dump.sql", dump.as_bytes());
        assert_eq!((sheets.holds, sheets.sheets.len()), (Holds::Sql, 0));
        assert_eq!(sheets.map.unwrap().nodes.len(), 1);
    }

    #[test]
    fn the_end_of_a_long_log_is_read_with_its_own_numbers() {
        let dir = crate::testutil::TempDir::new("filekind-log");
        let path = dir.path().join("long.log");
        let line = format!("2024-01-02 10:11:12 INFO {}\n", "x".repeat(8000));
        let count = MAX_DATA_BYTES as usize / line.len() + 100;
        std::fs::write(&path, line.repeat(count)).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let Shown::Tables(sheets) = read(file, &path, 100).unwrap().1 else {
            panic!();
        };
        let all = &sheets.sheets[0];
        assert_eq!((all.whole, all.total), (false, Some(count as u64)));
        assert_eq!(all.numbers.last(), Some(&(count as u32)));
        assert_eq!(
            all.numbers[0] as usize + all.row_count() - 1,
            count,
            "one after another"
        );
    }
}
