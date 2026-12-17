//! GGUF, what llama.cpp runs: what the file says of itself, name by name,
//! then where each tensor is.

use std::io::{Read, Seek};

use super::{MAX_ROWS, Model, Reader, Tensor, details_table, summary, tensors_table};

const MAX_TEXT: usize = 16 * 1024 * 1024;
/// How many of a list's are told.
const TOLD: u64 = 12;

/// How a type of tensor is packed: its name, so many numbers at a time, in
/// so many bytes.
fn packed(of: u32) -> Option<(&'static str, u64, u64)> {
    Some(match of {
        0 => ("F32", 1, 4),
        1 => ("F16", 1, 2),
        2 => ("Q4_0", 32, 18),
        3 => ("Q4_1", 32, 20),
        6 => ("Q5_0", 32, 22),
        7 => ("Q5_1", 32, 24),
        8 => ("Q8_0", 32, 34),
        9 => ("Q8_1", 32, 36),
        10 => ("Q2_K", 256, 84),
        11 => ("Q3_K", 256, 110),
        12 => ("Q4_K", 256, 144),
        13 => ("Q5_K", 256, 176),
        14 => ("Q6_K", 256, 210),
        15 => ("Q8_K", 256, 292),
        16 => ("IQ2_XXS", 256, 66),
        17 => ("IQ2_XS", 256, 74),
        18 => ("IQ3_XXS", 256, 98),
        19 => ("IQ1_S", 256, 50),
        20 => ("IQ4_NL", 32, 18),
        21 => ("IQ3_S", 256, 110),
        22 => ("IQ2_S", 256, 82),
        23 => ("IQ4_XS", 256, 136),
        24 => ("I8", 1, 1),
        25 => ("I16", 1, 2),
        26 => ("I32", 1, 4),
        27 => ("I64", 1, 8),
        28 => ("F64", 1, 8),
        29 => ("IQ1_M", 256, 56),
        30 => ("BF16", 1, 2),
        34 => ("TQ1_0", 256, 54),
        35 => ("TQ2_0", 256, 66),
        _ => return None,
    })
}

struct Gguf<R> {
    reader: Reader<R>,
    /// The first version's lengths are half as long.
    short: bool,
}

impl<R: Read + Seek> Gguf<R> {
    fn int(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.reader.array()?))
    }

    fn length(&mut self) -> Option<u64> {
        match self.short {
            true => self.int().map(u64::from),
            false => Some(u64::from_le_bytes(self.reader.array()?)),
        }
    }

    fn text(&mut self) -> Option<String> {
        let length = self.length()?;
        let bytes = self.reader.bytes(length, MAX_TEXT)?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// How long a value of the type `of` is, where they all are as long.
    fn fixed(of: u32) -> Option<u64> {
        Some(match of {
            0 | 1 | 7 => 1,
            2 | 3 => 2,
            4..=6 => 4,
            10..=12 => 8,
            _ => return None,
        })
    }

    fn value(&mut self, of: u32, depth: usize) -> Option<String> {
        Some(match of {
            0 => u8::from_le_bytes(self.reader.array()?).to_string(),
            1 => i8::from_le_bytes(self.reader.array()?).to_string(),
            2 => u16::from_le_bytes(self.reader.array()?).to_string(),
            3 => i16::from_le_bytes(self.reader.array()?).to_string(),
            4 => self.int()?.to_string(),
            5 => i32::from_le_bytes(self.reader.array()?).to_string(),
            6 => f32::from_le_bytes(self.reader.array()?).to_string(),
            7 => (self.reader.array::<1>()? != [0]).to_string(),
            8 => self.text()?,
            9 => {
                let of = self.int()?;
                let count = self.length()?;
                if depth > 4 {
                    return None;
                }
                let mut told = Vec::new();
                for _ in 0..count.min(TOLD) {
                    let value = self.value(of, depth + 1)?;
                    told.push(match of {
                        8 => format!("{value:?}"),
                        _ => value,
                    });
                }
                let left = count - told.len() as u64;
                match Self::fixed(of) {
                    Some(size) => self.reader.skip(left.checked_mul(size)?)?,
                    None => {
                        for _ in 0..left {
                            match of {
                                8 => {
                                    let length = self.length()?;
                                    self.reader.skip(length)?;
                                }
                                _ => drop(self.value(of, depth + 1)?),
                            }
                        }
                    }
                }
                match left {
                    0 => format!("[{}]", told.join(", ")),
                    _ => format!("{count} × [{}, …]", told.join(", ")),
                }
            }
            10 => u64::from_le_bytes(self.reader.array()?).to_string(),
            11 => i64::from_le_bytes(self.reader.array()?).to_string(),
            12 => f64::from_le_bytes(self.reader.array()?).to_string(),
            _ => return None,
        })
    }
}

pub fn read(file: impl Read + Seek) -> Option<Model> {
    let mut reader = Reader::new(file)?;
    (reader.array()? == *b"GGUF").then_some(())?;
    let version = u32::from_le_bytes(reader.array()?);
    // Anything else is one written the other way round, or to come.
    if !(1..=3).contains(&version) {
        return None;
    }
    let mut gguf = Gguf {
        reader,
        short: version == 1,
    };
    let count = gguf.length()?;
    let said = gguf.length()?;
    let mut told = Vec::new();
    for _ in 0..said.min(MAX_ROWS as u64) {
        let name = gguf.text()?;
        let of = gguf.int()?;
        told.push((name, gguf.value(of, 0)?));
    }
    let mut tensors = Vec::new();
    for _ in 0..count.min(MAX_ROWS as u64) {
        let name = gguf.text()?;
        let sides = gguf.int()?;
        if sides > 16 {
            return None;
        }
        let shape = (0..sides).map(|_| gguf.length()).collect::<Option<_>>()?;
        let of = gguf.int()?;
        gguf.reader.array::<8>()?;
        let mut tensor = Tensor {
            name,
            of: format!("{of}"),
            shape,
            bytes: None,
        };
        if let Some((of, at_once, bytes)) = packed(of) {
            tensor.of = of.to_string();
            tensor.bytes = (tensor.numbers() / at_once).checked_mul(bytes);
        }
        tensors.push(tensor);
    }
    let mut details = vec![("Format".to_string(), format!("GGUF {version}"))];
    details.extend(summary(&tensors));
    details.extend(told);
    Some(Model {
        tables: vec![tensors_table(&tensors), details_table(&details)],
        map: None,
    })
}
