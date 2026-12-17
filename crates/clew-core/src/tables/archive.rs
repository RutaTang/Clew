//! What an archive holds, listed and never taken out of it: the files of a
//! zip — whatever its name is, an app's and a package's among them — and of
//! a tar, packed or not.

use std::io::{BufReader, Read, Seek};
use std::path::{Path, PathBuf};

use super::workbook::civil;
use super::{CellKind, Table};

/// The most files listed.
const MAX_FILES: usize = 200_000;
/// How far into a packed tar its files are looked for.
const MAX_UNPACKED: u64 = 4 * 1024 * 1024 * 1024;
/// The most a file packed whole is taken apart to in memory.
pub const MAX_IN_MEMORY: usize = 256 * 1024 * 1024;

/// The columns of a listing, by number.
pub const NAME: usize = 0;
pub const SIZE: usize = 1;

/// How a file is packed, by its first bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packing {
    Gzip,
    Bzip2,
    Xz,
    Zstandard,
}

impl Packing {
    pub fn of(magic: &[u8]) -> Option<Packing> {
        Some(match magic {
            [0x1f, 0x8b, ..] => Packing::Gzip,
            [b'B', b'Z', b'h', ..] => Packing::Bzip2,
            [0xfd, b'7', b'z', b'X', ..] => Packing::Xz,
            [0x28, 0xb5, 0x2f, 0xfd, ..] => Packing::Zstandard,
            _ => return None,
        })
    }
}

/// The name a packed file has unpacked: `a.sql.gz` is `a.sql`.
pub fn inner_name(path: &Path) -> Option<PathBuf> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    matches!(ext.as_str(), "gz" | "bz2" | "xz" | "zst" | "zstd").then(|| path.with_extension(""))
}

/// A file being listed.
struct Entry {
    name: String,
    size: u64,
    /// How much room it takes packed, where each file is packed alone.
    packed: Option<u64>,
    modified: String,
    folder: bool,
}

/// `file` unpacked as it is read, and how much of it there may be.
pub fn unpacked<'f>(file: impl Read + 'f, packing: Packing) -> Option<Box<dyn Read + 'f>> {
    let mut file = BufReader::new(file);
    Some(match packing {
        Packing::Gzip => Box::new(flate2::bufread::MultiGzDecoder::new(file)),
        Packing::Bzip2 => Box::new(bzip2::bufread::MultiBzDecoder::new(file)),
        Packing::Xz => {
            let mut out = Capped(Vec::new());
            lzma_rs::xz_decompress(&mut file, &mut out).ok()?;
            Box::new(std::io::Cursor::new(out.0))
        }
        Packing::Zstandard => {
            let mut packed = Vec::new();
            file.take(MAX_IN_MEMORY as u64)
                .read_to_end(&mut packed)
                .ok()?;
            let out = super::parquet::unpack_zstandard(&packed, MAX_IN_MEMORY)?;
            Box::new(std::io::Cursor::new(out))
        }
    })
}

/// What is written to it, up to [`MAX_IN_MEMORY`].
struct Capped(Vec<u8>);

impl std::io::Write for Capped {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.0.len() + bytes.len() > MAX_IN_MEMORY {
            return Err(std::io::Error::other("too long to take apart"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Whether `block`, the first 512 bytes of a file, begin a tar.
pub fn is_tar(block: &[u8]) -> bool {
    block.get(257..262) == Some(b"ustar")
}

/// The files of the zip in `file`.
pub fn read_zip(file: impl Read + Seek) -> Option<Table> {
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).ok()?;
    let count = zip.len();
    let mut entries = Vec::with_capacity(count.min(MAX_FILES));
    for n in 0..count.min(MAX_FILES) {
        let Ok(file) = zip.by_index_raw(n) else {
            continue;
        };
        let modified = file.last_modified().filter(|at| at.is_valid());
        let Ok(name) = file.name() else { continue };
        let name = name.replace('\\', "/");
        entries.push(Entry {
            name,
            size: file.size(),
            packed: Some(file.compressed_size()),
            modified: modified.map_or(String::new(), |at| {
                format!(
                    "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                    at.year(),
                    at.month(),
                    at.day(),
                    at.hour(),
                    at.minute(),
                    at.second()
                )
            }),
            folder: file.is_dir(),
        });
    }
    let whole = count <= MAX_FILES;
    Some(listed(entries, whole, (!whole).then_some(count as u64)))
}

/// The files of the tar read from `file`: `None` where it is none.
pub fn read_tar(file: impl Read) -> Option<Table> {
    let mut tar = tar::Archive::new(file.take(MAX_UNPACKED));
    let mut entries = Vec::new();
    let mut whole = true;
    for entry in tar.entries().ok()? {
        let Ok(entry) = entry else {
            // Cut short, or not read so far in.
            whole = false;
            break;
        };
        if entries.len() >= MAX_FILES {
            whole = false;
            break;
        }
        let head = entry.header();
        let at = head.mtime().unwrap_or(0);
        entries.push(Entry {
            name: String::from_utf8_lossy(&entry.path_bytes()).into_owned(),
            size: entry.size(),
            packed: None,
            modified: if at == 0 { String::new() } else { moment(at) },
            folder: head.entry_type().is_dir(),
        });
    }
    (!entries.is_empty()).then(|| listed(entries, whole, None))
}

/// Seconds since 1970 as a date and a time.
fn moment(seconds: u64) -> String {
    let (year, month, day) = civil((seconds / 86_400).min(3_000_000) as i64);
    let of_day = seconds % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        of_day / 3600,
        of_day / 60 % 60,
        of_day % 60
    )
}

fn listed(mut entries: Vec<Entry>, whole: bool, total: Option<u64>) -> Table {
    for entry in &mut entries {
        let name = entry.name.trim_start_matches("./").trim_matches('/');
        entry.name = name.to_string();
    }
    entries.retain(|entry| !entry.name.is_empty() && entry.name != ".");
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    // A folder is known by what is in it: only an empty one is a row.
    let full: Vec<bool> = entries
        .iter()
        .enumerate()
        .map(|(n, entry)| {
            let mut next = entries[n + 1..].iter().take(64);
            let inside = |other: &Entry| {
                let rest = other.name.strip_prefix(entry.name.as_str());
                rest.is_some_and(|rest| rest.starts_with('/'))
            };
            entry.folder && next.any(inside)
        })
        .collect();
    let packed = entries.iter().any(|entry| entry.packed.is_some());
    let dated = entries.iter().any(|entry| !entry.modified.is_empty());
    let mut columns = vec!["Name", "Size"];
    if packed {
        columns.push("Packed");
    }
    if dated {
        columns.push("Modified");
    }
    let mut table = Table::of_columns("", &columns);
    (table.whole, table.total) = (whole, total);
    for (entry, full) in entries.iter().zip(full) {
        if full {
            continue;
        }
        let size = |table: &mut Table, size: Option<u64>| match size {
            Some(size) if !entry.folder => table.push(&size.to_string(), CellKind::Size),
            _ => table.push("", CellKind::Text),
        };
        match entry.folder {
            true => table.push(&format!("{}/", entry.name), CellKind::Text),
            false => table.push(&entry.name, CellKind::Text),
        }
        size(&mut table, Some(entry.size));
        if packed {
            size(&mut table, entry.packed);
        }
        if dated {
            table.push(&entry.modified, CellKind::Text);
        }
        table.end_row();
    }
    table
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use super::*;

    fn rows(table: &Table) -> Vec<String> {
        (0..table.row_count())
            .map(|row| {
                let cells = (0..table.column_count()).map(|column| table.cell(row, column).text);
                cells.collect::<Vec<_>>().join(" | ")
            })
            .collect()
    }

    #[test]
    fn a_zips_files_are_listed_with_their_sizes() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let at = zip::DateTime::from_date_and_time(2024, 1, 2, 10, 11, 12).unwrap();
        let options = zip::write::SimpleFileOptions::default().last_modified_time(at);
        zip.add_directory("src/", options).unwrap();
        zip.add_directory("empty/", options).unwrap();
        zip.start_file("src/main.rs", options).unwrap();
        zip.write_all(&[b'a'; 5000]).unwrap();
        zip.start_file("README", options).unwrap();
        zip.write_all(b"hi").unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let table = read_zip(Cursor::new(bytes)).unwrap();
        let names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Name", "Size", "Packed", "Modified"]);
        let rows = rows(&table);
        assert_eq!(rows[0], "README | 2 | 4 | 2024-01-02 10:11:12");
        assert_eq!(rows[1], "empty/ |  |  | 2024-01-02 10:11:12");
        assert!(rows[2].starts_with("src/main.rs | 5000 | "));
        assert_eq!(rows.len(), 3);
        assert_eq!(table.cell(0, SIZE).kind, CellKind::Size);
        assert!(read_zip(Cursor::new(b"PK\x03\x04no".to_vec())).is_none());
    }

    fn tar() -> Vec<u8> {
        let mut tar = tar::Builder::new(Vec::new());
        let mut add = |name: &str, bytes: &[u8]| {
            let mut head = tar::Header::new_gnu();
            head.set_size(bytes.len() as u64);
            head.set_mtime(1_704_190_272);
            head.set_cksum();
            tar.append_data(&mut head, name, bytes).unwrap();
        };
        add("a/b.txt", b"hello");
        let long = format!("a/{}.txt", "long".repeat(40));
        add(&long, b"");
        tar.into_inner().unwrap()
    }

    #[test]
    fn a_tar_is_listed_however_it_is_packed() {
        let bytes = tar();
        assert!(is_tar(&bytes[..512]));
        let first = "a/b.txt | 5 | 2024-01-02 10:11:12";
        assert_eq!(rows(&read_tar(&bytes[..]).unwrap())[0], first);
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), Default::default());
        gzip.write_all(&bytes).unwrap();
        let mut bzip = bzip2::write::BzEncoder::new(Vec::new(), Default::default());
        bzip.write_all(&bytes).unwrap();
        let mut xz = Vec::new();
        lzma_rs::xz_compress(&mut &bytes[..], &mut xz).unwrap();
        for packed in [gzip.finish().unwrap(), bzip.finish().unwrap(), xz] {
            let packing = Packing::of(&packed).unwrap();
            let table = read_tar(unpacked(&packed[..], packing).unwrap()).unwrap();
            assert_eq!(rows(&table)[0], first, "{packing:?}");
            assert_eq!(table.row_count(), 2);
            assert!(table.whole);
        }
        // Cut short: what is there of it.
        let cut = read_tar(&bytes[..1100]).unwrap();
        assert_eq!((cut.row_count(), cut.whole), (1, false));
        assert!(read_tar(&b"not one"[..]).is_none());
    }

    #[test]
    fn a_packed_file_is_known_by_its_name_unpacked() {
        assert_eq!(inner_name(Path::new("a/b.sql.gz")), Some("a/b.sql".into()));
        assert_eq!(inner_name(Path::new("a/b.sql")), None);
    }
}
