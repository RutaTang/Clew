//! Zstandard, read (RFC 8878): what most tools that write Parquet pack its
//! pages with. No dictionary of a file's own, which Parquet never names.
//!
//! Every length and offset in here is the file's word, and is held to what
//! there is: a damaged page is none, never a panic.

/// `packed`, unpacked: `None` for what is damaged, or longer than `size`.
pub fn unpack(packed: &[u8], size: usize) -> Option<Vec<u8>> {
    const MAGIC: u32 = 0xFD2F_B528;
    /// A frame of something else, to be stepped over: one of sixteen.
    const ASIDE: u32 = 0x184D_2A50;
    let mut out = Vec::with_capacity(size.min(64 << 20));
    let mut rest = packed;
    while !rest.is_empty() {
        match take_number(&mut rest, 4)? as u32 {
            MAGIC => frame(&mut rest, &mut out, size)?,
            magic if magic & !0xf == ASIDE => {
                let length = take_number(&mut rest, 4)? as usize;
                take(&mut rest, length)?;
            }
            _ => return None,
        }
    }
    Some(out)
}

fn take<'a>(rest: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
    let (taken, left) = rest.split_at_checked(count)?;
    *rest = left;
    Some(taken)
}

/// The number the next `bytes` are, the least of them first.
fn take_number(rest: &mut &[u8], bytes: usize) -> Option<u64> {
    let mut number = [0; 8];
    number[..bytes].copy_from_slice(take(rest, bytes)?);
    Some(u64::from_le_bytes(number))
}

/// What one block leaves for the next of its frame.
struct Kept {
    words: Option<Huffman>,
    /// The tables of the three codes of a sequence, as last given.
    lengths: Option<States>,
    offsets: Option<States>,
    matches: Option<States>,
    /// The last three offsets copied from.
    recent: [usize; 3],
}

fn frame(rest: &mut &[u8], out: &mut Vec<u8>, size: usize) -> Option<()> {
    let about = take_number(rest, 1)?;
    let single = about & 0x20 != 0;
    if about & 0x08 != 0 {
        return None;
    }
    if !single {
        // How far back it copies from: all of it is kept here.
        take(rest, 1)?;
    }
    let dictionary = take_number(rest, [0, 1, 2, 4][(about & 3) as usize])?;
    if dictionary != 0 {
        return None;
    }
    // How long it comes out: what its blocks make is what it is.
    let said = match about >> 6 {
        0 => usize::from(single),
        more => 1 << more,
    };
    take(rest, said)?;
    let start = out.len();
    let mut kept = Kept {
        words: None,
        lengths: None,
        offsets: None,
        matches: None,
        recent: [1, 4, 8],
    };
    loop {
        let head = take_number(rest, 3)? as usize;
        let length = head >> 3;
        match (head >> 1) & 3 {
            0 => {
                let raw = take(rest, length)?;
                (raw.len() <= size - out.len()).then(|| out.extend_from_slice(raw))?;
            }
            1 => {
                let byte = take(rest, 1)?[0];
                (length <= size - out.len()).then(|| out.resize(out.len() + length, byte))?;
            }
            2 => block(take(rest, length)?, out, start, size, &mut kept)?,
            _ => return None,
        }
        if head & 1 == 1 {
            break;
        }
    }
    if about & 0x04 != 0 {
        take(rest, 4)?;
    }
    Some(())
}

fn block(
    mut rest: &[u8],
    out: &mut Vec<u8>,
    start: usize,
    size: usize,
    kept: &mut Kept,
) -> Option<()> {
    let words = words(&mut rest, &mut kept.words)?;
    let mut words = words.as_slice();
    let count = match take_number(&mut rest, 1)? as usize {
        few @ 0..=127 => few,
        255 => take_number(&mut rest, 2)? as usize + 0x7f00,
        more => ((more - 128) << 8) + take_number(&mut rest, 1)? as usize,
    };
    if count > 0 {
        let modes = take_number(&mut rest, 1)?;
        let mut table = |shift: u32, code: &Code, kept: &mut Option<States>| -> Option<()> {
            match (modes >> shift) & 3 {
                0 => *kept = Some(States::of(code.usual, code.usual_log)?),
                1 => *kept = Some(States::one(take(&mut rest, 1)?[0])),
                2 => *kept = Some(States::read(&mut rest, code.most_log)?),
                // As the block before it had.
                _ => {}
            }
            let last = code.base.len();
            kept.as_ref()?
                .cells
                .iter()
                .all(|cell| usize::from(cell.symbol) < last)
                .then_some(())
        };
        table(6, &LENGTHS, &mut kept.lengths)?;
        table(4, &OFFSETS, &mut kept.offsets)?;
        table(2, &MATCHES, &mut kept.matches)?;
        let (lengths, offsets, matches) = (
            kept.lengths.as_ref()?,
            kept.offsets.as_ref()?,
            kept.matches.as_ref()?,
        );
        let mut bits = Backward::new(rest)?;
        let mut length_at = bits.read(lengths.log);
        let mut offset_at = bits.read(offsets.log);
        let mut match_at = bits.read(matches.log);
        for done in 1..=count {
            let length = lengths.cells[length_at as usize];
            let offset = offsets.cells[offset_at as usize];
            let matched = matches.cells[match_at as usize];
            let offset = (1u64 << offset.symbol) + bits.read(offset.symbol);
            let matched = MATCHES.value(matched.symbol, &mut bits);
            let length = LENGTHS.value(length.symbol, &mut bits);
            if done < count {
                length_at = lengths.next(length_at, &mut bits);
                match_at = matches.next(match_at, &mut bits);
                offset_at = offsets.next(offset_at, &mut bits);
            }
            if bits.at < 0 {
                return None;
            }
            let recent = &mut kept.recent;
            let offset = match (offset as usize, length) {
                (new @ 4.., _) => {
                    *recent = [new - 3, recent[0], recent[1]];
                    new - 3
                }
                (1, 1..) => recent[0],
                (2, 1..) | (1, 0) => {
                    recent.swap(0, 1);
                    recent[0]
                }
                (again, _) => {
                    let offset = match (again, length) {
                        (3, 0) => recent[0].checked_sub(1)?,
                        _ => recent[2],
                    };
                    *recent = [offset, recent[0], recent[1]];
                    offset
                }
            };
            let fresh = take(&mut words, length)?;
            if length + matched > size - out.len() {
                return None;
            }
            out.extend_from_slice(fresh);
            if offset == 0 || offset > out.len() - start {
                return None;
            }
            let from = out.len() - offset;
            if offset >= matched {
                out.extend_from_within(from..from + matched);
            } else {
                // Over what it copies: the same few bytes again and again.
                for at in from..from + matched {
                    out.push(out[at]);
                }
            }
        }
        if bits.at != 0 {
            return None;
        }
    }
    (words.len() <= size - out.len()).then(|| out.extend_from_slice(words))
}

/// The bytes a block has of its own, beside those it copies.
fn words(rest: &mut &[u8], kept: &mut Option<Huffman>) -> Option<Vec<u8>> {
    /// What a block comes to, at most.
    const MOST: usize = 128 << 10;
    let first = usize::from(*rest.first()?);
    let (kind, form) = (first & 3, (first >> 2) & 3);
    if kind < 2 {
        let size = match form {
            0 | 2 => take_number(rest, 1)? >> 3,
            1 => take_number(rest, 2)? >> 4,
            _ => take_number(rest, 3)? >> 4,
        } as usize;
        if size > MOST {
            return None;
        }
        return Some(match kind {
            0 => take(rest, size)?.to_vec(),
            _ => vec![take(rest, 1)?[0]; size],
        });
    }
    let (bytes, width) = [(3, 10), (3, 10), (4, 14), (5, 18)][form];
    let head = take_number(rest, bytes)? >> 4;
    let size = (head & ((1 << width) - 1)) as usize;
    let packed = (head >> width) as usize;
    if size > MOST {
        return None;
    }
    let mut packed = take(rest, packed)?;
    if kind == 2 {
        *kept = Some(Huffman::read(&mut packed)?);
    }
    let code = kept.as_ref()?;
    let mut out = Vec::with_capacity(size);
    if form == 0 {
        code.unpack(packed, size, &mut out)?;
        return Some(out);
    }
    let mut sizes = [0; 3];
    for size in &mut sizes {
        *size = take_number(&mut packed, 2)? as usize;
    }
    let each = size.div_ceil(4);
    for packed_size in sizes {
        code.unpack(take(&mut packed, packed_size)?, each, &mut out)?;
    }
    code.unpack(packed, size.checked_sub(3 * each)?, &mut out)?;
    Some(out)
}

/// Bits read from the last to the first, as they were written the other way
/// round: before the first there are zeros, and `at` is under 0.
struct Backward<'a> {
    bytes: &'a [u8],
    /// How many are left.
    at: i64,
}

impl<'a> Backward<'a> {
    /// The last byte's highest bit says where they begin.
    fn new(bytes: &'a [u8]) -> Option<Backward<'a>> {
        let last = *bytes.last()?;
        (last != 0).then(|| Backward {
            bytes,
            at: bytes.len() as i64 * 8 - i64::from(last.leading_zeros()) - 1,
        })
    }

    /// The next `count`, 31 at most, left unread.
    fn peek(&self, count: u8) -> u64 {
        let from = self.at - i64::from(count);
        if from < 0 {
            let left = self.at.clamp(0, 63);
            let missing = i64::from(count) - left;
            return (self.load(0) & ((1 << left) - 1)) << missing;
        }
        (self.load(from as usize / 8) >> (from % 8)) & ((1 << count) - 1)
    }

    fn load(&self, byte: usize) -> u64 {
        if let Some(whole) = self.bytes.get(byte..byte + 8) {
            return u64::from_le_bytes(whole.try_into().unwrap_or_default());
        }
        let mut number = [0; 8];
        for (into, from) in number.iter_mut().zip(self.bytes.iter().skip(byte)) {
            *into = *from;
        }
        u64::from_le_bytes(number)
    }

    fn read(&mut self, count: u8) -> u64 {
        let bits = self.peek(count);
        self.at -= i64::from(count);
        bits
    }
}

/// One state of a table of them ([`States`]): the symbol it stands for, and
/// where the next `bits` lead from `base`.
#[derive(Clone, Copy, Default)]
struct State {
    symbol: u8,
    bits: u8,
    base: u16,
}

/// A finite state entropy code's table: a symbol is the state one is in,
/// and the bits after it say which is next.
struct States {
    cells: Vec<State>,
    /// Two to this many states.
    log: u8,
}

impl States {
    /// The one symbol, every time.
    fn one(symbol: u8) -> States {
        States {
            cells: vec![State {
                symbol,
                ..State::default()
            }],
            log: 0,
        }
    }

    /// Read how often each symbol is from the head of `rest`.
    fn read(rest: &mut &[u8], most_log: u8) -> Option<States> {
        let mut at = 0;
        let bits = |at: usize, count: usize| -> usize {
            let byte = |i: usize| {
                rest.get(at / 8 + i)
                    .map_or(0, |&b| usize::from(b) << (8 * i))
            };
            ((byte(0) | byte(1) | byte(2)) >> (at % 8)) & ((1 << count) - 1)
        };
        let log = bits(at, 4) as u8 + 5;
        at += 4;
        if log > most_log {
            return None;
        }
        let mut often: Vec<i16> = Vec::new();
        let mut left = 1i32 << log;
        while left > 0 {
            if often.len() > 255 || at > rest.len() * 8 {
                return None;
            }
            // One of 0 to `left + 1`: those that can be said in a bit less
            // are.
            let values = left as usize + 1;
            let width = values.ilog2() as usize + 1;
            let short = (1 << width) - 1 - values;
            let low = bits(at, width - 1);
            let value = if low < short {
                at += width - 1;
                low
            } else {
                let value = bits(at, width);
                at += width;
                if value >= 1 << (width - 1) {
                    value - short
                } else {
                    value
                }
            };
            // Less than one in the table is −1, and takes a place too.
            let chance = value as i16 - 1;
            left -= i32::from(chance.abs());
            often.push(chance);
            // After a nought, how many more come: three, and it goes on.
            let mut more = if chance == 0 { 3 } else { 0 };
            while more == 3 {
                more = bits(at, 2);
                at += 2;
                often.resize(often.len() + more, 0);
            }
        }
        if left != 0 || often.len() > 256 {
            return None;
        }
        take(rest, at.div_ceil(8))?;
        States::of(&often, log)
    }

    /// The table of symbols as `often` as that, of two to `log` states.
    fn of(often: &[i16], log: u8) -> Option<States> {
        let size = 1usize << log;
        let mut cells = vec![State::default(); size];
        // The rare ones from the end, the rest spread over what is left.
        let mut end = size;
        for (symbol, _) in often.iter().enumerate().filter(|(_, n)| **n == -1) {
            end = end.checked_sub(1)?;
            cells[end].symbol = symbol as u8;
        }
        let step = (size >> 1) + (size >> 3) + 3;
        let mut at = 0;
        for (symbol, &count) in often.iter().enumerate() {
            for _ in 0..count.max(0) {
                cells[at].symbol = symbol as u8;
                loop {
                    at = (at + step) & (size - 1);
                    if at < end {
                        break;
                    }
                }
            }
        }
        let mut next: Vec<usize> = often.iter().map(|&n| n.unsigned_abs().into()).collect();
        for cell in &mut cells {
            let state = next.get_mut(usize::from(cell.symbol))?;
            cell.bits = log.checked_sub(state.checked_ilog2()? as u8)?;
            cell.base = ((*state << cell.bits).checked_sub(size)?) as u16;
            *state += 1;
        }
        Some(States { cells, log })
    }

    fn next(&self, state: u64, bits: &mut Backward<'_>) -> u64 {
        let cell = self.cells[state as usize];
        u64::from(cell.base) + bits.read(cell.bits)
    }
}

/// A Huffman code's table: by the next `log` bits, the byte they begin with
/// and how many of them it takes.
struct Huffman {
    cells: Vec<(u8, u8)>,
    log: u8,
}

impl Huffman {
    fn read(rest: &mut &[u8]) -> Option<Huffman> {
        const MOST_LOG: u32 = 11;
        let head = usize::from(take(rest, 1)?[0]);
        let mut weights: Vec<u8> = Vec::with_capacity(256);
        if head >= 128 {
            let count = head - 127;
            let packed = take(rest, count.div_ceil(2))?;
            weights.extend(packed.iter().flat_map(|&two| [two >> 4, two & 15]));
            weights.truncate(count);
        } else {
            let mut packed = take(rest, head)?;
            let states = States::read(&mut packed, 6)?;
            let mut bits = Backward::new(packed)?;
            // Two threads of states, by turns, until the bits run out.
            let mut now = bits.read(states.log);
            let mut other = bits.read(states.log);
            loop {
                if weights.len() > 254 {
                    return None;
                }
                weights.push(states.cells[now as usize].symbol);
                now = states.next(now, &mut bits);
                if bits.at < 0 {
                    weights.push(states.cells[other as usize].symbol);
                    break;
                }
                std::mem::swap(&mut now, &mut other);
            }
        }
        // The last weight is what is left to a whole.
        let mut sum = 0u32;
        for &weight in &weights {
            if u32::from(weight) > MOST_LOG {
                return None;
            }
            sum += (1 << weight) >> 1;
        }
        let log = sum.checked_ilog2()? + 1;
        let left = (1u32 << log) - sum;
        if log > MOST_LOG || !left.is_power_of_two() {
            return None;
        }
        weights.push(left.ilog2() as u8 + 1);
        let mut cells = Vec::with_capacity(1 << log);
        for weight in 1..=log as u8 {
            for (symbol, _) in weights.iter().enumerate().filter(|(_, w)| **w == weight) {
                let cell = (u8::try_from(symbol).ok()?, log as u8 + 1 - weight);
                cells.resize(cells.len() + (1 << (weight - 1)), cell);
            }
        }
        (cells.len() == 1 << log).then_some(Huffman {
            cells,
            log: log as u8,
        })
    }

    fn unpack(&self, packed: &[u8], size: usize, out: &mut Vec<u8>) -> Option<()> {
        let mut bits = Backward::new(packed)?;
        for _ in 0..size {
            let (byte, length) = self.cells[bits.peek(self.log) as usize];
            bits.at -= i64::from(length);
            out.push(byte);
        }
        (bits.at == 0).then_some(())
    }
}

/// One of the three codes of a sequence: what each symbol begins at and how
/// many bits follow it, and how often each is where a block does not say.
struct Code {
    base: &'static [(u32, u8)],
    usual: &'static [i16],
    usual_log: u8,
    most_log: u8,
}

impl Code {
    fn value(&self, symbol: u8, bits: &mut Backward<'_>) -> usize {
        let (base, more) = self.base[usize::from(symbol)];
        base as usize + bits.read(more) as usize
    }
}

const LENGTHS: Code = Code {
    base: &[
        (0, 0),
        (1, 0),
        (2, 0),
        (3, 0),
        (4, 0),
        (5, 0),
        (6, 0),
        (7, 0),
        (8, 0),
        (9, 0),
        (10, 0),
        (11, 0),
        (12, 0),
        (13, 0),
        (14, 0),
        (15, 0),
        (16, 1),
        (18, 1),
        (20, 1),
        (22, 1),
        (24, 2),
        (28, 2),
        (32, 3),
        (40, 3),
        (48, 4),
        (64, 6),
        (128, 7),
        (256, 8),
        (512, 9),
        (1024, 10),
        (2048, 11),
        (4096, 12),
        (8192, 13),
        (16384, 14),
        (32768, 15),
        (65536, 16),
    ],
    usual: &[
        4, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 2, 1, 1, 1,
        1, 1, -1, -1, -1, -1,
    ],
    usual_log: 6,
    most_log: 9,
};

/// An offset's symbol is how many bits follow it, its base two to that.
const OFFSETS: Code = Code {
    base: &[(0, 0); 32],
    usual: &[
        1, 1, 1, 1, 1, 1, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1,
    ],
    usual_log: 5,
    most_log: 8,
};

const MATCHES: Code = Code {
    base: &[
        (3, 0),
        (4, 0),
        (5, 0),
        (6, 0),
        (7, 0),
        (8, 0),
        (9, 0),
        (10, 0),
        (11, 0),
        (12, 0),
        (13, 0),
        (14, 0),
        (15, 0),
        (16, 0),
        (17, 0),
        (18, 0),
        (19, 0),
        (20, 0),
        (21, 0),
        (22, 0),
        (23, 0),
        (24, 0),
        (25, 0),
        (26, 0),
        (27, 0),
        (28, 0),
        (29, 0),
        (30, 0),
        (31, 0),
        (32, 0),
        (33, 0),
        (34, 0),
        (35, 1),
        (37, 1),
        (39, 1),
        (41, 1),
        (43, 2),
        (47, 2),
        (51, 3),
        (59, 3),
        (67, 4),
        (83, 4),
        (99, 5),
        (131, 7),
        (259, 8),
        (515, 9),
        (1027, 10),
        (2051, 11),
        (4099, 12),
        (8195, 13),
        (16387, 14),
        (32771, 15),
        (65539, 16),
    ],
    usual: &[
        1, 4, 3, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
        1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1, -1, -1,
    ],
    usual_log: 6,
    most_log: 9,
};

#[cfg(test)]
mod tests {
    use super::unpack;

    /// "Clew reads it. " thirty times over, as the zstd program packs it
    /// with no option.
    #[test]
    fn what_repeats_is_copied_and_damage_is_found() {
        let text = "Clew reads it. ".repeat(30);
        assert_eq!(unpack(PACKED, 4096).as_deref(), Some(text.as_bytes()));
        // Longer than it was said to be.
        assert_eq!(unpack(PACKED, 400), None);
        // Any bit of it wrong is no panic, nor a page without end.
        for at in 0..PACKED.len() {
            for bit in 0..8 {
                let mut damaged = PACKED.to_vec();
                damaged[at] ^= 1 << bit;
                assert!(unpack(&damaged, 4096).is_none_or(|out| out.len() <= 4096));
            }
            assert!(at < 4 || unpack(&PACKED[..at], 4096).is_none());
        }
    }

    const PACKED: &[u8] = &[
        0x28, 0xb5, 0x2f, 0xfd, 0x60, 0xc2, 0x00, 0xb5, 0x00, 0x00, 0x78, 0x43, 0x6c, 0x65, 0x77,
        0x20, 0x72, 0x65, 0x61, 0x64, 0x73, 0x20, 0x69, 0x74, 0x2e, 0x20, 0x01, 0x00, 0xb0, 0xa2,
        0xce, 0x3a,
    ];

    /// Every `.zst` in the folder CLEW_ZSTD_SWEEP names, held against the
    /// file it was made of, beside it.
    #[test]
    #[ignore = "reads the folder CLEW_ZSTD_SWEEP names"]
    fn sweep_zst_files() {
        let folder = std::env::var_os("CLEW_ZSTD_SWEEP").expect("a folder to read");
        let (mut same, mut bytes) = (0, 0);
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "zst") {
                continue;
            }
            let packed = std::fs::read(&path).unwrap();
            let said = path.with_extension("").with_extension("raw");
            let whole = std::fs::read(&said).unwrap();
            assert!(
                unpack(&packed, whole.len()).as_ref() == Some(&whole),
                "{}",
                path.display()
            );
            same += 1;
            bytes += whole.len();
        }
        println!("{same} files, {bytes} bytes, all the same");
    }
}
