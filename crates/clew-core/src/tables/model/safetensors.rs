//! Safetensors: the length of a head of JSON, the head, the numbers.

use std::io::{Read, Seek};

use serde_json::{Map, Value};

use super::{Model, Reader, Tensor, details_table, summary, tensors_table};

const MAX_HEAD: usize = 100 * 1024 * 1024;

pub fn read(file: impl Read + Seek) -> Option<Model> {
    let mut reader = Reader::new(file)?;
    let length = u64::from_le_bytes(reader.array()?);
    let head = reader.bytes(length, MAX_HEAD)?;
    let head: Map<String, Value> = serde_json::from_slice(&head).ok()?;
    let mut tensors: Vec<(u64, Tensor)> = Vec::new();
    let mut said = Vec::new();
    for (name, value) in head {
        if name == "__metadata__" {
            for (name, value) in value.as_object()? {
                let value = value.as_str().map_or(value.to_string(), str::to_string);
                said.push((name.clone(), value));
            }
            continue;
        }
        let place = |n: usize| value["data_offsets"][n].as_u64();
        let (from, to) = (place(0)?, place(1)?);
        let shape = value["shape"].as_array()?.iter();
        tensors.push((
            from,
            Tensor {
                name,
                of: value["dtype"].as_str()?.to_string(),
                shape: shape.map(Value::as_u64).collect::<Option<_>>()?,
                bytes: Some(to.checked_sub(from)?),
            },
        ));
    }
    // As they stand in the file, which is how the model goes through them.
    tensors.sort_by_key(|&(from, _)| from);
    let tensors: Vec<Tensor> = tensors.into_iter().map(|(_, tensor)| tensor).collect();
    let mut details = vec![("Format".to_string(), "Safetensors".to_string())];
    details.extend(summary(&tensors));
    details.extend(said);
    Some(Model {
        tables: vec![tensors_table(&tensors), details_table(&details)],
        map: None,
    })
}
