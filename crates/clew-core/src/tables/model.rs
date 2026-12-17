//! What a file of a trained model holds, read from its head: its tensors —
//! what each is called, of what type and shape, how much of the file it
//! is — what the file says of itself, and, of one that has it, the graph
//! its inputs go through. The weights themselves are stepped over, so one
//! of many gigabytes opens as one of a few kilobytes does; and nothing of
//! a file is ever run, a pickled one's neither.

pub mod gguf;
pub mod numpy;
pub mod onnx;
pub mod pickle;
pub mod safetensors;

use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use clew_protocol::ProjectMap;

use super::{CellKind, Table};

/// The most tensors, or nodes, told of.
const MAX_ROWS: usize = 200_000;

/// What is read of a model.
#[derive(Debug, Clone, Default)]
pub struct Model {
    pub tables: Vec<Table>,
    pub map: Option<ProjectMap>,
}

/// A tensor, as its file has it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tensor {
    pub name: String,
    pub of: String,
    pub shape: Vec<u64>,
    /// How much of the file it is.
    pub bytes: Option<u64>,
}

impl Tensor {
    /// How many numbers are in it.
    pub fn numbers(&self) -> u64 {
        self.shape
            .iter()
            .try_fold(1u64, |all, &n| all.checked_mul(n))
            .unwrap_or(u64::MAX)
    }
}

/// `64 × 3 × 7 × 7`; nothing for a lone number.
fn shape_of<T: std::fmt::Display>(shape: &[T]) -> String {
    let sides: Vec<String> = shape.iter().map(T::to_string).collect();
    sides.join(" × ")
}

/// How many bits a number of the type `of` is, by its name: `F16`, `I64`,
/// `BOOL`.
fn bits_of(of: &str) -> Option<u64> {
    let digits: String = of
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    match digits.parse() {
        Ok(bits) => Some(bits),
        Err(_) => of.eq_ignore_ascii_case("bool").then_some(8),
    }
}

fn tensors_table(tensors: &[Tensor]) -> Table {
    let sized = tensors.iter().any(|tensor| tensor.bytes.is_some());
    let columns = ["Name", "Type", "Shape", "Parameters", "Size"];
    let mut table = Table::of_columns("Tensors", &columns[..if sized { 5 } else { 4 }]);
    for tensor in tensors.iter().take(MAX_ROWS) {
        table.push(&tensor.name, CellKind::Text);
        table.push(&tensor.of, CellKind::Text);
        table.push(&shape_of(&tensor.shape), CellKind::Text);
        table.push(&tensor.numbers().to_string(), CellKind::Number);
        match tensor.bytes {
            Some(bytes) => table.push(&bytes.to_string(), CellKind::Size),
            None if sized => table.push("", CellKind::Text),
            None => {}
        }
        table.end_row();
    }
    if tensors.len() > MAX_ROWS {
        (table.whole, table.total) = (false, Some(tensors.len() as u64));
    }
    table
}

/// What a file says of itself: a name and a value a row.
fn details_table(details: &[(String, String)]) -> Table {
    let mut table = Table::of_columns("Details", &["Name", "Value"]);
    for (name, value) in details {
        table.push(name, CellKind::Text);
        table.push(value, super::kind_of(value));
        table.end_row();
    }
    table
}

/// What is said of any model by its tensors: how many numbers it was
/// trained to, and of what type.
fn summary(tensors: &[Tensor]) -> Vec<(String, String)> {
    let all: u64 = tensors
        .iter()
        .fold(0, |all, tensor| all.saturating_add(tensor.numbers()));
    let mut types: Vec<(&str, u64)> = Vec::new();
    for tensor in tensors {
        match types.iter_mut().find(|(of, _)| *of == tensor.of) {
            Some((_, numbers)) => *numbers = numbers.saturating_add(tensor.numbers()),
            None => types.push((&tensor.of, tensor.numbers())),
        }
    }
    types.sort_by_key(|&(_, numbers)| std::cmp::Reverse(numbers));
    let types: Vec<&str> = types.iter().map(|&(of, _)| of).collect();
    vec![
        ("Parameters".into(), all.to_string()),
        ("Tensors".into(), tensors.len().to_string()),
        ("Types".into(), types.join(", ")),
    ]
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// The model in `file`, named `path`, whose first bytes are `magic`:
/// `None` where it is none read here.
pub fn read(mut file: impl Read + Seek, path: &Path, magic: &[u8]) -> Option<Model> {
    let ext = extension(path);
    if magic.starts_with(b"GGUF") {
        return gguf::read(file);
    }
    if magic.starts_with(b"\x93NUMPY") {
        return numpy::read(file);
    }
    if magic.starts_with(b"PK\x03\x04") {
        return match ext.as_str() {
            "npz" => numpy::read_all(file),
            // What PyTorch saves, whatever it is named.
            _ => pickle::read(file),
        };
    }
    match ext.as_str() {
        "safetensors" => safetensors::read(file),
        "onnx" => {
            file.seek(SeekFrom::Start(0)).ok()?;
            onnx::read(file)
        }
        _ => None,
    }
}

/// A file read a piece at a time, from its start, each piece held to what
/// there is of it.
pub(super) struct Reader<R> {
    file: BufReader<R>,
    at: u64,
    end: u64,
}

impl<R: Read + Seek> Reader<R> {
    pub fn new(mut file: R) -> Option<Reader<R>> {
        let end = file.seek(SeekFrom::End(0)).ok()?;
        file.seek(SeekFrom::Start(0)).ok()?;
        Some(Reader {
            file: BufReader::with_capacity(1 << 16, file),
            at: 0,
            end,
        })
    }

    pub fn bytes(&mut self, count: u64, most: usize) -> Option<Vec<u8>> {
        if count > most as u64 || count > self.end.checked_sub(self.at)? {
            return None;
        }
        let mut bytes = vec![0; count as usize];
        self.file.read_exact(&mut bytes).ok()?;
        self.at += count;
        Some(bytes)
    }

    pub fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let mut bytes = [0; N];
        self.file.read_exact(&mut bytes).ok()?;
        self.at += N as u64;
        Some(bytes)
    }

    pub fn skip(&mut self, count: u64) -> Option<()> {
        if count > self.end.checked_sub(self.at)? {
            return None;
        }
        self.file.seek_relative(i64::try_from(count).ok()?).ok()?;
        self.at += count;
        Some(())
    }
}

#[cfg(test)]
mod tests;
