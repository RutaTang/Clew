//! What PyTorch saves: a zip of a pickle and its tensors' numbers. A
//! pickle is a program that makes the object again, and any program at
//! all; here it is read and never run: what it would call is written down
//! by name, and the tensors are found in what it would make of them.

use std::io::{BufReader, Read, Seek};

use super::{MAX_ROWS, Model, Tensor, bits_of, details_table, summary, tensors_table};

const MAX_PICKLE: u64 = 256 * 1024 * 1024;
const MAX_VALUES: usize = 20_000_000;

/// A value the program makes, by its place in [`Machine::values`].
type Id = usize;

#[derive(Debug, Clone)]
enum Value {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    List(Vec<Id>),
    Tuple(Vec<Id>),
    Dict(Vec<(Id, Id)>),
    /// A class or a function, by its name.
    Named(String),
    /// What calling one with these would make, and what is put in it.
    Made {
        by: Id,
        with: Id,
        state: Option<Id>,
        items: Vec<(Id, Id)>,
    },
    /// What the file says is kept elsewhere: a tensor's numbers.
    Kept(Id),
    Mark,
}

#[derive(Default)]
struct Machine {
    values: Vec<Value>,
    stack: Vec<Id>,
    memo: std::collections::HashMap<u32, Id>,
}

impl Machine {
    fn push(&mut self, value: Value) -> Option<()> {
        if self.values.len() >= MAX_VALUES {
            return None;
        }
        self.values.push(value);
        self.stack.push(self.values.len() - 1);
        Some(())
    }

    /// What was put on since the last mark.
    fn since_mark(&mut self) -> Option<Vec<Id>> {
        let mark = self
            .stack
            .iter()
            .rposition(|&id| matches!(self.values[id], Value::Mark))?;
        let values = self.stack.split_off(mark + 1);
        self.stack.pop();
        Some(values)
    }

    fn pairs(values: &[Id]) -> Vec<(Id, Id)> {
        values.chunks_exact(2).map(|two| (two[0], two[1])).collect()
    }

    fn set(&mut self, pairs: Vec<(Id, Id)>) -> Option<()> {
        match self.values.get_mut(*self.stack.last()?)? {
            Value::Dict(held) => held.extend(pairs),
            Value::Made { items, .. } => items.extend(pairs),
            _ => {}
        }
        Some(())
    }

    fn add(&mut self, values: Vec<Id>) -> Option<()> {
        if let Value::List(held) = self.values.get_mut(*self.stack.last()?)? {
            held.extend(values);
        }
        Some(())
    }

    fn run(&mut self, code: &[u8]) -> Option<Id> {
        let mut at = 0;
        let take = |at: &mut usize, count: usize| {
            let end = at.checked_add(count)?;
            let bytes = code.get(*at..end)?;
            *at = end;
            Some(bytes)
        };
        let number = |bytes: &[u8]| bytes.iter().rev().fold(0u64, |n, &b| n << 8 | u64::from(b));
        let line = |at: &mut usize| {
            let rest = code.get(*at..)?;
            let length = rest.iter().position(|&b| b == b'\n')?;
            *at += length + 1;
            Some(String::from_utf8_lossy(&rest[..length]).into_owned())
        };
        loop {
            let op = *code.get(at)?;
            at += 1;
            match op {
                // What version it is, and how it is cut up.
                0x80 => drop(take(&mut at, 1)?),
                0x95 => drop(take(&mut at, 8)?),
                b'.' => return self.stack.pop(),
                b'(' => self.push(Value::Mark)?,
                b'0' => drop(self.stack.pop()?),
                b'1' => drop(self.since_mark()?),
                b'2' => self.stack.push(*self.stack.last()?),
                b'N' => self.push(Value::None)?,
                0x88 => self.push(Value::Bool(true))?,
                0x89 => self.push(Value::Bool(false))?,
                b'K' => {
                    let int = take(&mut at, 1)?[0];
                    self.push(Value::Int(i64::from(int)))?;
                }
                b'M' => {
                    let int = number(take(&mut at, 2)?);
                    self.push(Value::Int(int as i64))?;
                }
                b'J' => {
                    let int = number(take(&mut at, 4)?) as u32 as i32;
                    self.push(Value::Int(i64::from(int)))?;
                }
                0x8a | 0x8b => {
                    let length = match op {
                        0x8a => take(&mut at, 1)?[0] as usize,
                        _ => number(take(&mut at, 4)?) as usize,
                    };
                    let bytes = take(&mut at, length)?;
                    let start = match bytes.last() {
                        Some(last) if last & 0x80 != 0 => -1i64,
                        _ => 0,
                    };
                    let low = &bytes[..bytes.len().min(8)];
                    let int = low.iter().rev().fold(start, |n, &b| n << 8 | i64::from(b));
                    self.push(Value::Int(int))?;
                }
                b'I' | b'L' => {
                    let said = line(&mut at)?;
                    let value = match said.as_str() {
                        "00" => Value::Bool(false),
                        "01" => Value::Bool(true),
                        said => Value::Int(said.trim_end_matches('L').parse().unwrap_or(0)),
                    };
                    self.push(value)?;
                }
                b'F' => {
                    let said = line(&mut at)?;
                    self.push(Value::Float(said.parse().unwrap_or(0.0)))?;
                }
                b'G' => {
                    let bytes = take(&mut at, 8)?.try_into().ok()?;
                    self.push(Value::Float(f64::from_be_bytes(bytes)))?;
                }
                b'S' | b'V' => {
                    let said = line(&mut at)?;
                    self.push(Value::Text(said.trim_matches(['\'', '"']).to_string()))?;
                }
                // Texts and bytes, their length in one, four or eight.
                0x8c | b'U' | b'C' | b'X' | b'T' | b'B' | 0x8d | 0x8e | 0x96 => {
                    let wide = match op {
                        0x8c | b'U' | b'C' => 1,
                        b'X' | b'T' | b'B' => 4,
                        _ => 8,
                    };
                    let length = usize::try_from(number(take(&mut at, wide)?)).ok()?;
                    let said = String::from_utf8_lossy(take(&mut at, length)?).into_owned();
                    self.push(Value::Text(said))?;
                }
                b']' | 0x8f => self.push(Value::List(Vec::new()))?,
                b')' => self.push(Value::Tuple(Vec::new()))?,
                b'}' => self.push(Value::Dict(Vec::new()))?,
                b'l' | 0x91 => {
                    let held = self.since_mark()?;
                    self.push(Value::List(held))?;
                }
                b't' => {
                    let held = self.since_mark()?;
                    self.push(Value::Tuple(held))?;
                }
                b'd' => {
                    let held = self.since_mark()?;
                    self.push(Value::Dict(Self::pairs(&held)))?;
                }
                0x85..=0x87 => {
                    let count = (op - 0x84) as usize;
                    let from = self.stack.len().checked_sub(count)?;
                    let held = self.stack.split_off(from);
                    self.push(Value::Tuple(held))?;
                }
                b'a' => {
                    let value = self.stack.pop()?;
                    self.add(vec![value])?;
                }
                b'e' | 0x90 => {
                    let values = self.since_mark()?;
                    self.add(values)?;
                }
                b's' => {
                    let value = self.stack.pop()?;
                    let key = self.stack.pop()?;
                    self.set(vec![(key, value)])?;
                }
                b'u' => {
                    let values = self.since_mark()?;
                    self.set(Self::pairs(&values))?;
                }
                b'c' => {
                    let module = line(&mut at)?;
                    let name = line(&mut at)?;
                    self.push(Value::Named(format!("{module}.{name}")))?;
                }
                0x93 => {
                    let name = self.stack.pop()?;
                    let module = self.stack.pop()?;
                    let name = format!("{}.{}", self.text(module)?, self.text(name)?);
                    self.push(Value::Named(name))?;
                }
                b'R' | 0x81 => {
                    let with = self.stack.pop()?;
                    let by = self.stack.pop()?;
                    self.make(by, with)?;
                }
                0x92 => {
                    self.stack.pop()?;
                    let with = self.stack.pop()?;
                    let by = self.stack.pop()?;
                    self.make(by, with)?;
                }
                b'i' => {
                    let module = line(&mut at)?;
                    let name = line(&mut at)?;
                    let held = self.since_mark()?;
                    self.push(Value::Named(format!("{module}.{name}")))?;
                    self.push(Value::Tuple(held))?;
                    let with = self.stack.pop()?;
                    let by = self.stack.pop()?;
                    self.make(by, with)?;
                }
                b'o' => {
                    let mut held = self.since_mark()?;
                    let by = (!held.is_empty()).then(|| held.remove(0))?;
                    self.push(Value::Tuple(held))?;
                    let with = self.stack.pop()?;
                    self.make(by, with)?;
                }
                b'b' => {
                    let put = self.stack.pop()?;
                    let last = *self.stack.last()?;
                    if let Value::Made { state, .. } = self.values.get_mut(last)? {
                        *state = Some(put);
                    }
                }
                b'Q' => {
                    let id = self.stack.pop()?;
                    self.push(Value::Kept(id))?;
                }
                b'P' => {
                    let said = line(&mut at)?;
                    self.push(Value::Text(said))?;
                }
                b'q' | b'r' | b'p' | 0x94 => {
                    let place = match op {
                        b'q' => u32::from(take(&mut at, 1)?[0]),
                        b'r' => number(take(&mut at, 4)?) as u32,
                        b'p' => line(&mut at)?.parse().ok()?,
                        _ => self.memo.len() as u32,
                    };
                    self.memo.insert(place, *self.stack.last()?);
                }
                b'h' | b'j' | b'g' => {
                    let place = match op {
                        b'h' => u32::from(take(&mut at, 1)?[0]),
                        b'j' => number(take(&mut at, 4)?) as u32,
                        _ => line(&mut at)?.parse().ok()?,
                    };
                    self.stack.push(*self.memo.get(&place)?);
                }
                _ => return None,
            }
        }
    }

    fn make(&mut self, by: Id, with: Id) -> Option<()> {
        self.push(Value::Made {
            by,
            with,
            state: None,
            items: Vec::new(),
        })
    }

    fn text(&self, id: Id) -> Option<&str> {
        match self.values.get(id)? {
            Value::Text(text) | Value::Named(text) => Some(text),
            _ => None,
        }
    }

    fn ints(&self, id: Id) -> Option<Vec<u64>> {
        let of = |&id: &Id| match self.values.get(id)? {
            Value::Int(int) => u64::try_from(*int).ok(),
            _ => None,
        };
        match self.values.get(id)? {
            Value::Tuple(held) | Value::List(held) => held.iter().map(of).collect(),
            // `torch.Size((3, 4))`
            Value::Made { with, .. } => match self.values.get(*with)? {
                Value::Tuple(held) => self.ints(*held.first()?),
                _ => None,
            },
            _ => None,
        }
    }

    /// The tensor that calling `by` with `with` would make.
    fn tensor(&self, by: Id, with: Id) -> Option<Tensor> {
        let name = self.text(by)?;
        let Value::Tuple(with) = self.values.get(with)? else {
            return None;
        };
        let name = name.rsplit('.').next()?;
        if !name.starts_with("_rebuild_tensor") {
            return None;
        }
        // `_rebuild_tensor_v2(storage, offset, size, stride, …)`
        let Value::Kept(storage) = self.values.get(*with.first()?)? else {
            return None;
        };
        // `("storage", torch.FloatStorage, "0", "cpu", 64)`
        let Value::Tuple(storage) = self.values.get(*storage)? else {
            return None;
        };
        let of = match self.values.get(*storage.get(1)?)? {
            Value::Named(of) => of.rsplit('.').next()?.trim_end_matches("Storage"),
            _ => "",
        };
        let of = match of {
            "Float" => "float32",
            "Double" => "float64",
            "Half" => "float16",
            "BFloat16" => "bfloat16",
            "Long" => "int64",
            "Int" => "int32",
            "Short" => "int16",
            "Char" => "int8",
            "Byte" => "uint8",
            "Bool" => "bool",
            of => of,
        };
        let shape = self.ints(*with.get(2)?)?;
        let mut tensor = Tensor {
            name: String::new(),
            of: of.to_string(),
            shape,
            bytes: None,
        };
        tensor.bytes = bits_of(of).and_then(|bits| tensor.numbers().checked_mul(bits / 8));
        Some(tensor)
    }

    /// Every tensor in `id`, each named by the way to it.
    fn find(&self, id: Id, path: &str, depth: usize, out: &mut Found) {
        out.steps += 1;
        if depth > 60 || out.tensors.len() >= MAX_ROWS || out.steps > 2_000_000 {
            return;
        }
        let under = |key: &str| match (path.is_empty(), key) {
            // How PyTorch itself keeps a module's parts, and no part.
            (_, "_parameters" | "_modules" | "_buffers" | "_metadata") => path.to_string(),
            (true, key) => key.to_string(),
            (false, key) => format!("{path}.{key}"),
        };
        let named = |key: Id| match self.values.get(key) {
            Some(Value::Text(text)) => text.clone(),
            Some(Value::Int(int)) => int.to_string(),
            _ => "?".into(),
        };
        match self.values.get(id) {
            Some(Value::Dict(held)) => {
                for &(key, value) in held {
                    self.find(value, &under(&named(key)), depth + 1, out);
                }
            }
            Some(Value::List(held) | Value::Tuple(held)) => {
                for (n, &value) in held.iter().enumerate() {
                    self.find(value, &under(&n.to_string()), depth + 1, out);
                }
            }
            Some(Value::Made {
                by,
                with,
                state,
                items,
            }) => {
                if let Some(tensor) = self.tensor(*by, *with) {
                    let name = path.to_string();
                    out.tensors.push(Tensor { name, ..tensor });
                    return;
                }
                let by = self.text(*by).unwrap_or_default();
                if by.ends_with("_rebuild_parameter")
                    && let Some(Value::Tuple(with)) = self.values.get(*with)
                    && let Some(&tensor) = with.first()
                {
                    return self.find(tensor, path, depth + 1, out);
                }
                if let Some(state) = state {
                    self.find(*state, path, depth + 1, out);
                }
                for &(key, value) in items {
                    self.find(value, &under(&named(key)), depth + 1, out);
                }
            }
            // What a checkpoint says beside its tensors: `epoch`, `lr`.
            Some(value) if depth <= 3 && !path.is_empty() && out.said.len() < 200 => {
                let said = match value {
                    Value::Int(int) => int.to_string(),
                    Value::Float(float) => float.to_string(),
                    Value::Bool(yes) => yes.to_string(),
                    Value::Text(text) if text.len() < 400 => text.clone(),
                    _ => return,
                };
                out.said.push((path.to_string(), said));
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct Found {
    tensors: Vec<Tensor>,
    said: Vec<(String, String)>,
    steps: usize,
}

/// The tensors of what PyTorch saved in `file`: `None` for a zip of
/// anything else.
pub fn read(file: impl Read + Seek) -> Option<Model> {
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).ok()?;
    let name = zip
        .file_names()
        .filter_map(|name| Some(name.ok()?.into_owned()))
        .find(|name| name == "data.pkl" || name.ends_with("/data.pkl"))?;
    let mut code = Vec::new();
    let pickled = zip.by_name(&name).ok()?;
    pickled.take(MAX_PICKLE).read_to_end(&mut code).ok()?;
    let mut machine = Machine::default();
    let whole = machine.run(&code)?;
    let mut found = Found::default();
    machine.find(whole, "", 0, &mut found);
    let mut details = vec![("Format".to_string(), "PyTorch".to_string())];
    details.extend(summary(&found.tensors));
    details.extend(found.said);
    Some(Model {
        tables: vec![tensors_table(&found.tensors), details_table(&details)],
        map: None,
    })
}
