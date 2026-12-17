//! NumPy's arrays: one in a file (`.npy`), or several in a zip (`.npz`),
//! each with its numbers as rows.

use std::io::{BufReader, Read, Seek};

use super::{Model, Tensor, details_table, shape_of, tensors_table};
use crate::tables::{CellKind, MAX_COLUMNS, Room, Table};

/// The most of an array kept in the other order — a column after another —
/// read to be turned round.
const MAX_TURNED: u64 = 64 * 1024 * 1024;

/// What an array's head says.
struct Head {
    tensor: Tensor,
    of: Of,
    /// A column after another, not a row after another.
    columns_first: bool,
}

/// The type of an array's values, as NumPy writes it: `<f4`.
#[derive(Debug, Clone, Copy)]
struct Of {
    big: bool,
    kind: u8,
    size: usize,
}

impl Of {
    fn read(descr: &str) -> Option<Of> {
        let big = descr.starts_with('>');
        let said = descr.strip_prefix(['<', '>', '|', '=']).unwrap_or(descr);
        let kind = said.bytes().next().filter(u8::is_ascii)?;
        let digits = said[1..].split('[').next()?;
        Some(Of {
            big,
            kind,
            size: digits.parse::<usize>().ok().filter(|n| *n < 1 << 20)?,
        })
    }

    /// How many bytes one is: a wide character is four.
    fn bytes(&self) -> usize {
        match self.kind {
            b'U' => self.size * 4,
            _ => self.size,
        }
    }

    fn name(&self) -> String {
        let of = match self.kind {
            b'f' => "float",
            b'i' => "int",
            b'u' => "uint",
            b'b' => return "bool".into(),
            b'c' => "complex",
            b'U' => return "str".into(),
            b'S' | b'a' => return "bytes".into(),
            b'M' => return "datetime64".into(),
            b'm' => return "timedelta64".into(),
            b'V' => return "void".into(),
            _ => "?",
        };
        format!("{of}{}", self.size * 8)
    }

    /// Write the value that is `bytes`.
    fn write(&self, table: &mut Table, bytes: &[u8]) {
        let int = || {
            let mut wide = [0u8; 8];
            let size = bytes.len().min(8);
            match self.big {
                true => wide[8 - size..].copy_from_slice(&bytes[..size]),
                false => {
                    for (to, from) in wide.iter_mut().rev().zip(&bytes[..size]) {
                        *to = *from;
                    }
                }
            }
            u64::from_be_bytes(wide)
        };
        let float = |bytes: &[u8]| -> Option<f64> {
            let mut ordered = bytes.to_vec();
            if self.big {
                ordered.reverse();
            }
            Some(match ordered.len() {
                2 => f64::from(half(u16::from_le_bytes(ordered.try_into().ok()?))),
                4 => {
                    // As short as the number it is says it.
                    let short = f32::from_le_bytes(ordered.try_into().ok()?);
                    short.to_string().parse().ok()?
                }
                8 => f64::from_le_bytes(ordered.try_into().ok()?),
                _ => return None,
            })
        };
        match self.kind {
            b'b' => table.push(if bytes == [0] { "False" } else { "True" }, CellKind::Bool),
            b'u' => table.push(&int().to_string(), CellKind::Number),
            b'i' | b'M' | b'm' => {
                let away = 64 - 8 * self.size.clamp(1, 8) as u32;
                let signed = (int() << away) as i64 >> away;
                table.push(&signed.to_string(), CellKind::Number);
            }
            b'f' => match float(bytes) {
                Some(number) => table.push(&number.to_string(), CellKind::Number),
                None => table.push("…", CellKind::Nested),
            },
            b'c' => {
                let (real, rest) = bytes.split_at(bytes.len() / 2);
                let said = match (float(real), float(rest)) {
                    (Some(real), Some(rest)) if rest < 0.0 => format!("{real}{rest}j"),
                    (Some(real), Some(rest)) => format!("{real}+{rest}j"),
                    _ => "…".into(),
                };
                table.push(&said, CellKind::Text);
            }
            b'U' => {
                let wide = |four: &[u8]| {
                    let four: [u8; 4] = four.try_into().unwrap_or_default();
                    let code = match self.big {
                        true => u32::from_be_bytes(four),
                        false => u32::from_le_bytes(four),
                    };
                    char::from_u32(code)
                };
                let said: String = bytes.chunks_exact(4).filter_map(wide).collect();
                table.push(said.trim_end_matches('\0'), CellKind::Text);
            }
            b'S' | b'a' => {
                let said = String::from_utf8_lossy(bytes);
                table.push(said.trim_end_matches('\0'), CellKind::Text);
            }
            _ => table.push("…", CellKind::Nested),
        }
    }
}

/// A number of sixteen bits with a point, as one of thirty-two.
fn half(bits: u16) -> f32 {
    let sign = if bits >> 15 == 1 { -1.0f32 } else { 1.0 };
    let (exponent, part) = (i32::from(bits >> 10 & 0x1f), f32::from(bits & 0x3ff));
    sign * match exponent {
        0 => part * 2f32.powi(-24),
        31 if part == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + part / 1024.0) * 2f32.powi(exponent - 15),
    }
}

/// The head of the array in `file`, which is left where its numbers are.
fn head(file: &mut impl Read) -> Option<Head> {
    let mut magic = [0u8; 8];
    file.read_exact(&mut magic).ok()?;
    if !magic.starts_with(b"\x93NUMPY") {
        return None;
    }
    let length = match magic[6] {
        1 => {
            let mut length = [0; 2];
            file.read_exact(&mut length).ok()?;
            u32::from(u16::from_le_bytes(length))
        }
        _ => {
            let mut length = [0; 4];
            file.read_exact(&mut length).ok()?;
            u32::from_le_bytes(length)
        }
    };
    if length > 1 << 24 {
        return None;
    }
    let mut said = vec![0; length as usize];
    file.read_exact(&mut said).ok()?;
    let said = String::from_utf8_lossy(&said).into_owned();
    // A dictionary as Python writes one.
    let after = |name: &str| {
        let at = said.find(name)? + name.len();
        Some(said[at..].trim_start_matches(['\'', '"', ':', ' ']))
    };
    let shape = after("shape")?.strip_prefix('(')?.split(')').next()?;
    let shape = shape
        .split(',')
        .map(str::trim)
        .filter(|side| !side.is_empty())
        .map(|side| side.trim_end_matches('L').parse().ok())
        .collect::<Option<Vec<u64>>>()?;
    let descr = after("descr")?;
    // A record of several is told of, and its values are not.
    let of = Of::read(descr.split(['\'', '"']).next()?).unwrap_or(Of {
        big: false,
        kind: b'V',
        size: 0,
    });
    let columns_first = after("fortran_order")?.starts_with("True");
    let mut tensor = Tensor {
        name: String::new(),
        of: of.name(),
        shape,
        bytes: None,
    };
    if of.size > 0 {
        tensor.bytes = tensor.numbers().checked_mul(of.bytes() as u64);
    }
    Some(Head {
        tensor,
        of,
        columns_first,
    })
}

/// The numbers of an array, as rows of its last side; one of one side, a
/// number a row.
fn values(name: &str, head: &Head, file: &mut impl Read, room: Room) -> Table {
    let mut table = Table::named(name);
    let size = head.of.bytes();
    let shape = &head.tensor.shape;
    let across = match shape.len() {
        0 | 1 => 1,
        _ => shape[shape.len() - 1],
    };
    let rows = match across {
        0 => 0,
        across => head.tensor.numbers() / across,
    };
    let shown = (across as usize).min(MAX_COLUMNS);
    let turned = head.columns_first && shape.len() > 1;
    let long = head.tensor.bytes.unwrap_or(u64::MAX);
    if size == 0 || turned && (shape.len() != 2 || long > MAX_TURNED) {
        (table.whole, table.total) = (rows == 0, (rows > 0).then_some(rows));
        return table;
    }
    let mut kept = Vec::new();
    if turned && file.take(long).read_to_end(&mut kept).is_err() {
        table.whole = false;
        return table;
    }
    let mut line = vec![0; if turned { 0 } else { across as usize * size }];
    for row in 0..rows {
        if room.full(&table) {
            (table.whole, table.total) = (false, Some(rows));
            break;
        }
        if turned {
            for column in 0..shown {
                let at = (column * rows as usize + row as usize) * size;
                let bytes = kept.get(at..at + size).unwrap_or(&[]);
                head.of.write(&mut table, bytes);
            }
        } else {
            if file.read_exact(&mut line).is_err() {
                (table.whole, table.total) = (false, Some(rows));
                break;
            }
            for bytes in line.chunks_exact(size).take(shown) {
                head.of.write(&mut table, bytes);
            }
        }
        table.end_row();
        // As Python counts them.
        table.numbers.push(row as u32);
    }
    table
}

pub fn read(file: impl Read + Seek) -> Option<Model> {
    let mut file = BufReader::new(file);
    let head = head(&mut file)?;
    let mut details = vec![
        ("Format".to_string(), "NumPy".to_string()),
        ("Type".into(), head.tensor.of.clone()),
        ("Shape".into(), shape_of(&head.tensor.shape)),
    ];
    if head.columns_first {
        details.push(("Order".into(), "Fortran".into()));
    }
    let values = values("Values", &head, &mut file, Room::new());
    Some(Model {
        tables: vec![values, details_table(&details)],
        map: None,
    })
}

pub fn read_all(file: impl Read + Seek) -> Option<Model> {
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).ok()?;
    let names: Vec<String> = zip
        .file_names()
        .filter_map(|name| Some(name.ok()?.into_owned()))
        .filter(|name| name.ends_with(".npy"))
        .collect();
    let mut arrays = Vec::new();
    let mut tables = Vec::new();
    let mut room = Room::new();
    for (n, file) in names.iter().enumerate() {
        let mut read = zip.by_name(file).ok()?;
        let Some(head) = head(&mut read) else {
            continue;
        };
        let name = file.trim_end_matches(".npy");
        let table = values(name, &head, &mut read, room.shared(names.len() - n));
        room = room.after(&table);
        tables.push(table);
        arrays.push(Tensor {
            name: name.to_string(),
            ..head.tensor
        });
    }
    if arrays.is_empty() {
        return None;
    }
    tables.insert(0, tensors_table(&arrays));
    Some(Model { tables, map: None })
}
