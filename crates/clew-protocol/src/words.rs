//! Runs of 32-bit numbers on the wire: base64 of their little-endian bytes,
//! in a JSON string — a table's million cells as a JSON array of numbers is
//! ten bytes a cell and each one parsed on the way in.
//!
//! Used as `#[serde(with = "crate::words")]` on a `Vec<u32>` field.

use serde::{Deserializer, Serializer, de};

pub(crate) fn serialize<S: Serializer>(words: &[u32], serializer: S) -> Result<S::Ok, S::Error> {
    let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    crate::bytes::serialize(&bytes, serializer)
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<u32>, D::Error> {
    let bytes = crate::bytes::deserialize(deserializer)?;
    if bytes.len() % 4 != 0 {
        return Err(de::Error::custom("not a whole number of 32-bit words"));
    }
    Ok(bytes
        .chunks_exact(4)
        .map(|word| u32::from_le_bytes([word[0], word[1], word[2], word[3]]))
        .collect())
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Frame {
        #[serde(with = "crate::words")]
        words: Vec<u32>,
    }

    #[test]
    fn words_cross_as_a_base64_string_and_come_back_whole() {
        let frame = Frame {
            words: vec![0, 1, u32::MAX],
        };
        let json = serde_json::to_string(&frame).unwrap();
        assert_eq!(json, r#"{"words":"AAAAAAEAAAD/////"}"#);
        assert_eq!(serde_json::from_str::<Frame>(&json).unwrap(), frame);
        // Cut in the middle of a word: refused, not read short.
        assert!(serde_json::from_str::<Frame>(r#"{"words":"AAAA"}"#).is_err());
    }
}
