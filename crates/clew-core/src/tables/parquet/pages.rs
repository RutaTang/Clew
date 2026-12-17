//! A column's pages: unpacked, and their values and levels read, a page at
//! a time as the rows are.

use std::io::{Read, Seek, SeekFrom};

use super::Primitive;
use super::thrift::{Chunk, PageHead, Thrift, page_head};

/// The most one page is unpacked to.
const MAX_PAGE: usize = 512 * 1024 * 1024;
/// The most read for a page's head, which carries its least and greatest
/// value, and those may be long.
const MAX_HEAD: usize = 16 * 1024 * 1024;

/// One value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Value<'a> {
    Bool(bool),
    Int(i64),
    /// A time as it was kept before: 96 bits of it.
    Old([u8; 12]),
    Float(f32),
    Double(f64),
    Bytes(&'a [u8]),
}

/// A page's values, or the words they are named from.
#[derive(Debug, Default)]
enum Values {
    #[default]
    None,
    Bool(Vec<bool>),
    Int(Vec<i64>),
    Old(Vec<[u8; 12]>),
    Float(Vec<f32>),
    Double(Vec<f64>),
    /// Each where it ends; they begin at `0`.
    Bytes {
        bytes: Vec<u8>,
        ends: Vec<usize>,
    },
    /// By their number among the column's words.
    Named(Vec<u32>),
}

impl Values {
    fn get(&self, at: usize) -> Option<Value<'_>> {
        Some(match self {
            Values::None | Values::Named(_) => return None,
            Values::Bool(values) => Value::Bool(*values.get(at)?),
            Values::Int(values) => Value::Int(*values.get(at)?),
            Values::Old(values) => Value::Old(*values.get(at)?),
            Values::Float(values) => Value::Float(*values.get(at)?),
            Values::Double(values) => Value::Double(*values.get(at)?),
            Values::Bytes { bytes, ends } => {
                let end = *ends.get(at)?;
                let start = if at == 0 { 0 } else { ends[at - 1] };
                Value::Bytes(bytes.get(start..end)?)
            }
        })
    }
}

/// A column being read: the page it is in, and where in it.
pub(super) struct Leaf {
    of: Primitive,
    codec: i32,
    /// Whether its pages can be read at all.
    here: bool,
    /// Where the next page is, and where the last ends.
    next: u64,
    end: u64,
    /// The values in pages not read yet.
    left: i64,
    words: Values,
    values: Values,
    defs: Vec<u16>,
    reps: Vec<u16>,
    /// The entry next read, of `count`; and the value, of those there are.
    at: usize,
    count: usize,
    value_at: usize,
}

impl Leaf {
    pub fn new(of: Primitive, chunk: &Chunk) -> Leaf {
        Leaf {
            of,
            codec: chunk.codec,
            here: chunk.here,
            next: chunk.start,
            end: chunk.start.saturating_add(chunk.size),
            left: chunk.values,
            words: Values::None,
            values: Values::None,
            defs: Vec::new(),
            reps: Vec::new(),
            at: 0,
            count: 0,
            value_at: 0,
        }
    }

    /// See that there is an entry to read, reading the next page for it
    /// where this one is done: `None` after the last, or where the page
    /// cannot be read.
    pub fn fill(&mut self, file: &mut (impl Read + Seek)) -> Option<()> {
        while self.at >= self.count {
            if !self.here || self.left <= 0 || self.next >= self.end {
                return None;
            }
            self.read_page(file)?;
        }
        Some(())
    }

    /// How deep the next entry is defined, and from how deep it repeats.
    pub fn def(&self) -> u16 {
        self.defs.get(self.at).copied().unwrap_or(self.of.def)
    }

    pub fn rep(&self) -> u16 {
        self.reps.get(self.at).copied().unwrap_or(0)
    }

    /// The next entry's value, where it is defined as deep as one is.
    pub fn value(&self) -> Option<Value<'_>> {
        if self.def() != self.of.def {
            return None;
        }
        match &self.values {
            Values::Named(names) => self.words.get(*names.get(self.value_at)? as usize),
            values => values.get(self.value_at),
        }
    }

    pub fn advance(&mut self) {
        self.value_at += usize::from(self.def() == self.of.def);
        self.at += 1;
    }

    fn read_page(&mut self, file: &mut (impl Read + Seek)) -> Option<()> {
        let (head, head_size) = read_head(file, self.next)?;
        if head.unpacked > MAX_PAGE || head.packed > MAX_PAGE {
            return None;
        }
        let start = self.next + head_size as u64;
        self.next = start + head.packed as u64;
        // Neither words nor values: an index of the pages.
        if !matches!(head.of, 0 | 2 | 3) {
            return Some(());
        }
        file.seek(SeekFrom::Start(start)).ok()?;
        // Grown as it is read: a size gone wrong is no room to be had.
        let mut packed = Vec::new();
        file.by_ref()
            .take(head.packed as u64)
            .read_to_end(&mut packed)
            .ok()?;
        if packed.len() < head.packed {
            return None;
        }
        match head.of {
            2 => {
                let bytes = unpack(self.codec, packed, head.unpacked)?;
                self.words = self.plain(&bytes, head.values)?;
            }
            0 => {
                let bytes = unpack(self.codec, packed, head.unpacked)?;
                let mut rest = &bytes[..];
                let levels = |rest: &mut &[u8], most: u16, encoding: i32| {
                    levels_before(rest, most, encoding, head.values)
                };
                self.reps = levels(&mut rest, self.of.rep, head.rep_encoding)?;
                self.defs = levels(&mut rest, self.of.def, head.def_encoding)?;
                self.take_values(&head, rest)?;
            }
            _ => {
                // The levels stand before what is packed, as they are.
                let (reps, rest) = packed.split_at_checked(head.rep_bytes)?;
                let (defs, rest) = rest.split_at_checked(head.def_bytes)?;
                self.reps = levels_of(reps, self.of.rep, head.values)?;
                self.defs = levels_of(defs, self.of.def, head.values)?;
                let unpacked = head.unpacked.checked_sub(head.rep_bytes + head.def_bytes)?;
                let bytes = match head.is_packed {
                    true => unpack(self.codec, rest.to_vec(), unpacked)?,
                    false => rest.to_vec(),
                };
                self.take_values(&head, &bytes)?;
            }
        }
        Some(())
    }

    /// Take a page's values from `bytes`, its levels read.
    fn take_values(&mut self, head: &PageHead, bytes: &[u8]) -> Option<()> {
        let count = match self.of.def {
            0 => head.values,
            most => self.defs.iter().filter(|&&def| def == most).count(),
        };
        self.values = match count {
            0 => Values::None,
            _ => self.decode(head.encoding, bytes, count)?,
        };
        self.left -= head.values as i64;
        (self.at, self.count, self.value_at) = (0, head.values, 0);
        Some(())
    }

    /// `count` values written as `encoding` writes them.
    fn decode(&self, encoding: i32, bytes: &[u8], count: usize) -> Option<Values> {
        match encoding {
            0 => self.plain(bytes, count),
            // By number: how many bits each takes, and then the numbers.
            2 | 8 => {
                let (&bits, rest) = bytes.split_first()?;
                Some(Values::Named(runs(rest, bits.into(), count)?))
            }
            // Yes and no, in runs.
            3 if self.of.physical == 0 => {
                let (length, rest) = bytes.split_first_chunk::<4>()?;
                let runs = runs(rest.get(..u32::from_le_bytes(*length) as usize)?, 1, count)?;
                Some(Values::Bool(runs.into_iter().map(|one| one != 0).collect()))
            }
            5 => {
                let (values, _) = deltas(bytes, count)?;
                Some(Values::Int(match self.of.physical {
                    1 => values.into_iter().map(|v| i64::from(v as i32)).collect(),
                    _ => values,
                }))
            }
            6 => {
                let (lengths, rest) = deltas(bytes, count)?;
                end_to_end(&lengths, rest)
            }
            // Each as much of the one before it as it shares, and the rest.
            7 => {
                let (shared, rest) = deltas(bytes, count)?;
                let (lengths, rest) = deltas(rest, count)?;
                let Values::Bytes { bytes: own, ends } = end_to_end(&lengths, rest)? else {
                    return None;
                };
                let mut out = Vec::new();
                let mut out_ends = Vec::with_capacity(count);
                let (mut before, mut own_start) = (0..0, 0);
                for (shared, own_end) in shared.into_iter().zip(ends) {
                    let shared = usize::try_from(shared).ok()?;
                    let start = out.len();
                    if shared > before.len() || start.saturating_add(shared) > MAX_PAGE {
                        return None;
                    }
                    out.extend_from_within(before.start..before.start + shared);
                    out.extend_from_slice(&own[own_start..own_end]);
                    own_start = own_end;
                    before = start..out.len();
                    out_ends.push(out.len());
                }
                self.kept(Values::Bytes {
                    bytes: out,
                    ends: out_ends,
                })
            }
            // The values' first bytes, then their second ones.
            9 => {
                let size = self.size()?;
                let total = count.checked_mul(size)?;
                let streams = bytes.get(..total)?;
                let mut out = vec![0; total];
                for (at, &byte) in streams.iter().enumerate() {
                    out[at % count * size + at / count] = byte;
                }
                self.plain(&out, count)
            }
            _ => None,
        }
    }

    /// The bytes a value takes, where each takes as many.
    fn size(&self) -> Option<usize> {
        match self.of.physical {
            1 | 4 => Some(4),
            2 | 5 => Some(8),
            3 => Some(12),
            7 => Some(self.of.length).filter(|&length| length > 0),
            _ => None,
        }
    }

    /// Values written one after the other, as they are.
    fn plain(&self, bytes: &[u8], count: usize) -> Option<Values> {
        match self.of.physical {
            0 => {
                let bytes = bytes.get(..count.div_ceil(8))?;
                return Some(Values::Bool(
                    (0..count)
                        .map(|at| bytes[at / 8] >> (at % 8) & 1 != 0)
                        .collect(),
                ));
            }
            6 => {
                let mut out = Vec::with_capacity(bytes.len());
                let mut ends = Vec::with_capacity(count.min(bytes.len() / 4 + 1));
                let mut rest = bytes;
                for _ in 0..count {
                    let (length, after) = rest.split_first_chunk::<4>()?;
                    let length = u32::from_le_bytes(*length) as usize;
                    let (value, after) = after.split_at_checked(length)?;
                    out.extend_from_slice(value);
                    ends.push(out.len());
                    rest = after;
                }
                return Some(Values::Bytes { bytes: out, ends });
            }
            _ => {}
        }
        let size = self.size()?;
        let bytes = bytes.get(..count.checked_mul(size)?)?;
        let values = Values::Bytes {
            bytes: bytes.to_vec(),
            ends: (1..=count).map(|at| at * size).collect(),
        };
        self.kept(values)
    }

    /// Values given as their bytes, as what their column keeps.
    fn kept(&self, values: Values) -> Option<Values> {
        let Values::Bytes { bytes, ends } = values else {
            return Some(values);
        };
        fn each<const N: usize, T>(bytes: &[u8], of: impl Fn([u8; N]) -> T) -> Vec<T> {
            bytes
                .chunks_exact(N)
                .map(|value| of(value.try_into().unwrap_or([0; N])))
                .collect()
        }
        Some(match self.of.physical {
            1 => Values::Int(each(&bytes, |b| i64::from(i32::from_le_bytes(b)))),
            2 => Values::Int(each(&bytes, i64::from_le_bytes)),
            3 => Values::Old(each(&bytes, |b| b)),
            4 => Values::Float(each(&bytes, f32::from_le_bytes)),
            5 => Values::Double(each(&bytes, f64::from_le_bytes)),
            _ => Values::Bytes { bytes, ends },
        })
    }
}

/// The head of the page at `at`, and its size: read from a little of the
/// file, and from more where that is not all of it.
fn read_head(file: &mut (impl Read + Seek), at: u64) -> Option<(PageHead, usize)> {
    let mut most = 4 * 1024;
    loop {
        let mut bytes = Vec::with_capacity(most);
        file.seek(SeekFrom::Start(at)).ok()?;
        file.by_ref()
            .take(most as u64)
            .read_to_end(&mut bytes)
            .ok()?;
        let mut t = Thrift::new(&bytes);
        if let Some(head) = page_head(&mut t).filter(|_| t.at <= bytes.len()) {
            return Some((head, t.at));
        }
        if bytes.len() < most || most >= MAX_HEAD {
            return None;
        }
        most *= 16;
    }
}

/// The levels that stand first in `rest`, which is left after them: `count`
/// of them, none past `most`; and none at all where every one is 0.
fn levels_before(rest: &mut &[u8], most: u16, encoding: i32, count: usize) -> Option<Vec<u16>> {
    if most == 0 {
        return Some(Vec::new());
    }
    let bits = u16::BITS - most.leading_zeros();
    // As the first files had them: the greatest bit of each first.
    if encoding == 4 {
        let (levels, after) = rest.split_at_checked((count * bits as usize).div_ceil(8))?;
        *rest = after;
        let bit = |at: usize| u16::from(levels[at / 8] >> (7 - at % 8) & 1);
        return Some(
            (0..count)
                .map(|level| {
                    (0..bits as usize)
                        .fold(0, |value, b| value << 1 | bit(level * bits as usize + b))
                })
                .collect(),
        );
    }
    let (length, after) = rest.split_first_chunk::<4>()?;
    let (levels, after) = after.split_at_checked(u32::from_le_bytes(*length) as usize)?;
    *rest = after;
    levels_of(levels, most, count)
}

fn levels_of(bytes: &[u8], most: u16, count: usize) -> Option<Vec<u16>> {
    if most == 0 {
        return Some(Vec::new());
    }
    let bits = u16::BITS - most.leading_zeros();
    let levels = runs(bytes, bits, count)?;
    Some(levels.into_iter().map(|level| level as u16).collect())
}

/// `count` numbers of `bits` bits, in runs of the same one and of eights
/// packed together.
fn runs(bytes: &[u8], bits: u32, count: usize) -> Option<Vec<u32>> {
    if bits > 32 || count > MAX_PAGE {
        return None;
    }
    if bits == 0 {
        return Some(vec![0; count]);
    }
    let mut out = Vec::with_capacity(count.min(1 << 20));
    let mut t = Varints { bytes, at: 0 };
    while out.len() < count {
        let head = t.next()?;
        let many = usize::try_from(head >> 1).ok()?;
        if head & 1 == 0 {
            let size = bits.div_ceil(8) as usize;
            let value = t
                .take(size)?
                .iter()
                .rev()
                .fold(0u32, |value, &byte| value << 8 | u32::from(byte));
            out.resize(out.len() + many.min(count - out.len()), value);
        } else {
            let packed = many.checked_mul(bits as usize)?;
            // The last eights may be cut short of what they would take.
            let packed = t.take(packed.min(t.bytes.len() - t.at))?;
            let here = (count - out.len()).min(many.checked_mul(8)?);
            let held = packed.len() * 8 / bits as usize;
            if held < here {
                return None;
            }
            unpack_bits(packed, bits, here, |value| out.push(value as u32));
        }
    }
    Some(out)
}

/// `count` numbers of `bits` bits packed together, the least bit of each
/// first. `packed` holds as many.
fn unpack_bits(packed: &[u8], bits: u32, count: usize, mut take: impl FnMut(u64)) {
    let mask = if bits == 64 {
        u64::MAX
    } else {
        (1 << bits) - 1
    };
    for index in 0..count {
        let bit = index * bits as usize;
        // Up to nine bytes hold one of 64 bits.
        let mut value = 0u128;
        for (n, byte) in packed[bit / 8..].iter().take(9).enumerate() {
            value |= u128::from(*byte) << (8 * n);
        }
        take((value >> (bit % 8)) as u64 & mask);
    }
}

struct Varints<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Varints<'a> {
    fn next(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = *self.bytes.get(self.at)?;
            self.at += 1;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn signed(&mut self) -> Option<i64> {
        let value = self.next()?;
        Some((value >> 1) as i64 ^ -((value & 1) as i64))
    }

    fn take(&mut self, many: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(many)?;
        let bytes = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(bytes)
    }
}

/// `count` numbers written each as what it is more than the one before,
/// and what stands after them.
fn deltas(bytes: &[u8], count: usize) -> Option<(Vec<i64>, &[u8])> {
    let mut t = Varints { bytes, at: 0 };
    let block = usize::try_from(t.next()?).ok()?;
    let minis = usize::try_from(t.next()?).ok()?;
    let total = usize::try_from(t.next()?).ok()?;
    let mut value = t.signed()?;
    if minis == 0 || block == 0 || !block.is_multiple_of(minis) || total < count || total > MAX_PAGE
    {
        return None;
    }
    let mini = block / minis;
    let mut out = Vec::with_capacity(total.min(1 << 20));
    if total > 0 {
        out.push(value);
    }
    while out.len() < total {
        let least = t.signed()?;
        let widths = t.take(minis)?;
        for &bits in widths {
            if out.len() >= total {
                break;
            }
            if bits > 64 {
                return None;
            }
            let packed = t.take(mini.checked_mul(bits.into())?.div_ceil(8))?;
            let here = mini.min(total - out.len());
            unpack_bits(packed, bits.into(), here, |more| {
                value = value.wrapping_add(least).wrapping_add(more as i64);
                out.push(value);
            });
        }
    }
    out.truncate(count);
    Some((out, &bytes[t.at..]))
}

/// Values of these `lengths`, one after the other in `bytes`.
fn end_to_end(lengths: &[i64], bytes: &[u8]) -> Option<Values> {
    let mut end = 0usize;
    let mut ends = Vec::with_capacity(lengths.len());
    for &length in lengths {
        end = end.checked_add(usize::try_from(length).ok()?)?;
        ends.push(end);
    }
    Some(Values::Bytes {
        bytes: bytes.get(..end)?.to_vec(),
        ends,
    })
}

/// `packed` as it was before `codec` packed it, `size` bytes: `None` for
/// what is not read here.
fn unpack(codec: i32, packed: Vec<u8>, size: usize) -> Option<Vec<u8>> {
    let read_all = |from: &mut dyn Read| {
        let mut out = Vec::with_capacity(size);
        from.take(size as u64).read_to_end(&mut out).ok()?;
        Some(out)
    };
    let out = match codec {
        0 => packed,
        1 => snappy(&packed, size)?,
        2 => read_all(&mut flate2::read::MultiGzDecoder::new(&packed[..]))?,
        4 => read_all(&mut brotli_decompressor::Decompressor::new(
            &packed[..],
            4096,
        ))?,
        // Framed as Hadoop frames it — or, by some writers, not.
        5 => hadoop_lz4(&packed, size).or_else(|| lz4(&packed, size))?,
        6 => super::zstandard::unpack(&packed, size)?,
        7 => lz4(&packed, size)?,
        _ => return None,
    };
    (out.len() == size).then_some(out)
}

/// Repeat `many` bytes of `out` from `back` before its end, which they may
/// run over.
fn repeat(out: &mut Vec<u8>, back: usize, many: usize, size: usize) -> Option<()> {
    let start = out.len().checked_sub(back).filter(|_| back > 0)?;
    if out.len() + many > size {
        return None;
    }
    if many <= back {
        out.extend_from_within(start..start + many);
    } else {
        for at in start..start + many {
            out.push(out[at]);
        }
    }
    Some(())
}

/// Snappy's own format, with no frame about it.
fn snappy(packed: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut t = Varints {
        bytes: packed,
        at: 0,
    };
    if usize::try_from(t.next()?).ok()? != size {
        return None;
    }
    let mut out = Vec::with_capacity(size);
    let number = |bytes: &[u8]| {
        bytes
            .iter()
            .rev()
            .fold(0usize, |value, &byte| value << 8 | usize::from(byte))
    };
    while t.at < packed.len() {
        let tag = t.take(1)?[0];
        let high = usize::from(tag >> 2);
        match tag & 3 {
            0 => {
                let many = match high {
                    0..=59 => high + 1,
                    _ => number(t.take(high - 59)?) + 1,
                };
                if out.len() + many > size {
                    return None;
                }
                out.extend_from_slice(t.take(many)?);
            }
            1 => {
                let back = (high >> 3) << 8 | usize::from(t.take(1)?[0]);
                repeat(&mut out, back, (high & 7) + 4, size)?;
            }
            2 => {
                let back = number(t.take(2)?);
                repeat(&mut out, back, high + 1, size)?;
            }
            _ => {
                let back = number(t.take(4)?);
                repeat(&mut out, back, high + 1, size)?;
            }
        }
    }
    Some(out)
}

/// An LZ4 block.
fn lz4(packed: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut t = Varints {
        bytes: packed,
        at: 0,
    };
    let mut out = Vec::with_capacity(size);
    // A length of 15 goes on in the bytes after it, while they are full.
    fn length(t: &mut Varints<'_>, nibble: u8) -> Option<usize> {
        let mut many = usize::from(nibble);
        if nibble == 15 {
            loop {
                let more = t.take(1)?[0];
                many += usize::from(more);
                if more != 255 {
                    break;
                }
            }
        }
        Some(many)
    }
    while t.at < packed.len() {
        let token = t.take(1)?[0];
        let literal = length(&mut t, token >> 4)?;
        if out.len() + literal > size {
            return None;
        }
        out.extend_from_slice(t.take(literal)?);
        if t.at == packed.len() {
            break;
        }
        let back = t.take(2)?;
        let back = usize::from(u16::from_le_bytes([back[0], back[1]]));
        let many = length(&mut t, token & 15)? + 4;
        repeat(&mut out, back, many, size)?;
    }
    Some(out)
}

/// LZ4 blocks each under its two sizes, unpacked and packed.
fn hadoop_lz4(packed: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(size);
    let mut rest = packed;
    while !rest.is_empty() {
        let (unpacked, after) = rest.split_first_chunk::<4>()?;
        let (length, after) = after.split_first_chunk::<4>()?;
        let (block, after) = after.split_at_checked(u32::from_be_bytes(*length) as usize)?;
        let unpacked = u32::from_be_bytes(*unpacked) as usize;
        if out.len() + unpacked > size {
            return None;
        }
        let block = lz4(block, unpacked).filter(|block| block.len() == unpacked)?;
        out.extend_from_slice(&block);
        rest = after;
    }
    Some(out)
}
