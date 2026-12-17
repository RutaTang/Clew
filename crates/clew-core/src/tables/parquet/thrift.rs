//! How a Parquet file describes itself: Thrift's compact protocol, as much
//! of it as is read here — the schema, where each column's values are, and
//! what each page is.

/// Bytes read one value after the other; `None` past their end.
#[derive(Debug, Clone)]
pub(super) struct Thrift<'a> {
    bytes: &'a [u8],
    pub at: usize,
}

/// How deep what is passed over may be in itself.
const MAX_DEPTH: usize = 64;
/// The most fields a file's schema is read with, and its groups of rows.
const MAX_LIST: usize = 1_000_000;

// The types a field or a list's values are of.
const TRUE: u8 = 1;
const FALSE: u8 = 2;
const BYTE: u8 = 3;
const DOUBLE: u8 = 7;
const BINARY: u8 = 8;
const LIST: u8 = 9;
const SET: u8 = 10;
const MAP: u8 = 11;
const STRUCT: u8 = 12;

impl<'a> Thrift<'a> {
    pub fn new(bytes: &'a [u8]) -> Thrift<'a> {
        Thrift { bytes, at: 0 }
    }

    fn byte(&mut self) -> Option<u8> {
        let byte = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(byte)
    }

    fn varint(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    pub fn int(&mut self) -> Option<i64> {
        let value = self.varint()?;
        Some((value >> 1) as i64 ^ -((value & 1) as i64))
    }

    fn i32(&mut self) -> Option<i32> {
        i32::try_from(self.int()?).ok()
    }

    fn binary(&mut self) -> Option<&'a [u8]> {
        let length = usize::try_from(self.varint()?).ok()?;
        let end = self.at.checked_add(length)?;
        let bytes = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(bytes)
    }

    fn text(&mut self) -> Option<String> {
        Some(String::from_utf8_lossy(self.binary()?).into_owned())
    }

    /// Read a record: `read` is given each field's number and type, and
    /// says whether it read it. One it did not is passed over.
    pub fn record(
        &mut self,
        mut read: impl FnMut(&mut Self, i64, u8) -> Option<bool>,
    ) -> Option<()> {
        let mut id = 0i64;
        loop {
            let head = self.byte()?;
            let of = head & 0x0f;
            if of == 0 {
                return Some(());
            }
            id = match head >> 4 {
                0 => self.int()?,
                on => id.checked_add(i64::from(on))?,
            };
            let before = self.at;
            if !read(self, id, of)? {
                self.at = before;
                self.pass(of, 0)?;
            }
        }
    }

    /// Read a list, each of its values by `read`.
    fn list<T>(&mut self, mut read: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let (count, _) = self.list_head()?;
        let mut out = Vec::with_capacity(count.min(1024));
        for _ in 0..count {
            out.push(read(self)?);
        }
        Some(out)
    }

    fn list_head(&mut self) -> Option<(usize, u8)> {
        let head = self.byte()?;
        let count = match head >> 4 {
            15 => usize::try_from(self.varint()?).ok()?,
            count => usize::from(count),
        };
        (count <= MAX_LIST).then_some((count, head & 0x0f))
    }

    /// Go past a value of the type `of`.
    fn pass(&mut self, of: u8, depth: usize) -> Option<()> {
        if depth > MAX_DEPTH {
            return None;
        }
        match of {
            TRUE | FALSE => {}
            BYTE => {
                self.byte()?;
            }
            DOUBLE => self.at = self.at.checked_add(8)?,
            BINARY => {
                self.binary()?;
            }
            LIST | SET => {
                let (count, of) = self.list_head()?;
                for _ in 0..count {
                    self.pass_in_list(of, depth)?;
                }
            }
            MAP => {
                let count = self.varint()?;
                if count > 0 {
                    let types = self.byte()?;
                    for _ in 0..count {
                        self.pass_in_list(types >> 4, depth)?;
                        self.pass_in_list(types & 0x0f, depth)?;
                    }
                }
            }
            STRUCT => loop {
                let head = self.byte()?;
                if head & 0x0f == 0 {
                    break;
                }
                if head >> 4 == 0 {
                    self.int()?;
                }
                self.pass(head & 0x0f, depth + 1)?;
            },
            // The numbers of 16, 32 and 64 bits.
            4..=6 => {
                self.varint()?;
            }
            _ => return None,
        }
        Some(())
    }

    /// Go past one of a list's: a yes or no there is a byte.
    fn pass_in_list(&mut self, of: u8, depth: usize) -> Option<()> {
        match of {
            TRUE | FALSE => self.byte().map(|_| ()),
            of => self.pass(of, depth + 1),
        }
    }
}

/// What a file says of itself.
#[derive(Debug, Default)]
pub(super) struct Meta {
    /// Its schema: each field, and after it the fields it is made of.
    pub elements: Vec<Element>,
    pub rows: i64,
    pub groups: Vec<Group>,
}

/// A field of the schema.
#[derive(Debug, Clone, Default)]
pub(super) struct Element {
    pub name: String,
    /// How its values are kept; none for a record.
    pub physical: Option<i32>,
    pub length: usize,
    pub repetition: i32,
    pub children: usize,
    pub logical: Logical,
}

/// Some of the file's rows: where each column's values of them are.
#[derive(Debug, Default)]
pub(super) struct Group {
    pub chunks: Vec<Chunk>,
    pub rows: i64,
}

/// A column's values for a group's rows.
#[derive(Debug, Clone, Default)]
pub(super) struct Chunk {
    pub codec: i32,
    pub values: i64,
    /// Where its pages begin in the file, the one of its words first.
    pub start: u64,
    /// The bytes they take.
    pub size: u64,
    /// Whether they are in this file, and can be read.
    pub here: bool,
}

/// What a column's values mean, over how they are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Logical {
    #[default]
    Plain,
    Text,
    Enum,
    Json,
    Uuid,
    Null,
    Map,
    List,
    Date,
    Time {
        unit: Unit,
    },
    Timestamp {
        unit: Unit,
        utc: bool,
    },
    Decimal {
        scale: i32,
        precision: i32,
    },
    Integer {
        bits: u8,
        signed: bool,
    },
    Interval,
    Half,
}

/// What a time is counted in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unit {
    Millis,
    Micros,
    Nanos,
}

impl Unit {
    /// The digits after the point of a second it goes to.
    pub fn digits(self) -> usize {
        match self {
            Unit::Millis => 3,
            Unit::Micros => 6,
            Unit::Nanos => 9,
        }
    }

    /// `time` as whole seconds, and what is over of the next.
    pub fn split(self, time: i64) -> (i64, i64) {
        let a_second = 10i64.pow(self.digits() as u32);
        (time.div_euclid(a_second), time.rem_euclid(a_second))
    }
}

pub(super) fn meta(bytes: &[u8]) -> Option<Meta> {
    let mut meta = Meta::default();
    Thrift::new(bytes).record(|t, id, of| {
        match (id, of) {
            (2, LIST) => meta.elements = t.list(element)?,
            (3, _) => meta.rows = t.int()?,
            (4, LIST) => meta.groups = t.list(group)?,
            _ => return Some(false),
        }
        Some(true)
    })?;
    Some(meta)
}

fn element(t: &mut Thrift<'_>) -> Option<Element> {
    let mut element = Element::default();
    let (mut converted, mut scale, mut precision) = (None, 0, 0);
    let mut logical = None;
    t.record(|t, id, of| {
        match (id, of) {
            (1, _) => element.physical = Some(t.i32()?),
            (2, _) => element.length = usize::try_from(t.i32()?).ok()?,
            (3, _) => element.repetition = t.i32()?,
            (4, BINARY) => element.name = t.text()?,
            (5, _) => element.children = usize::try_from(t.i32()?).ok()?,
            (6, _) => converted = Some(t.i32()?),
            (7, _) => scale = t.i32()?,
            (8, _) => precision = t.i32()?,
            (10, STRUCT) => logical = self::logical(t)?,
            _ => return Some(false),
        }
        Some(true)
    })?;
    // A record that says how many fields it has, none, has no type.
    element.logical = logical
        .or_else(|| converted.and_then(|of| older(of, scale, precision)))
        .unwrap_or_default();
    Some(element)
}

/// What a column's values mean, as files say it now: `None` for what is
/// not read here by its meaning.
fn logical(t: &mut Thrift<'_>) -> Option<Option<Logical>> {
    let mut found = None;
    t.record(|t, id, of| {
        if of != STRUCT {
            return Some(false);
        }
        // What it says more of it: two numbers, a yes or no, a unit.
        let (mut first, mut second) = (0, 0);
        let (mut yes, mut unit) = (false, Unit::Millis);
        t.record(|t, id, of| {
            match (id, of) {
                (1 | 2, TRUE) => yes = true,
                (1 | 2, FALSE) => yes = false,
                (1, BYTE) => first = i32::from(t.byte()?),
                (2, STRUCT) => t.record(|_, id, _| {
                    unit = match id {
                        2 => Unit::Micros,
                        3 => Unit::Nanos,
                        _ => Unit::Millis,
                    };
                    Some(false)
                })?,
                (1, 4..=6) => first = t.i32()?,
                (2, 4..=6) => second = t.i32()?,
                _ => return Some(false),
            }
            Some(true)
        })?;
        found = match id {
            1 => Some(Logical::Text),
            2 => Some(Logical::Map),
            3 => Some(Logical::List),
            4 => Some(Logical::Enum),
            5 => Some(Logical::Decimal {
                scale: first,
                precision: second,
            }),
            6 => Some(Logical::Date),
            7 => Some(Logical::Time { unit }),
            8 => Some(Logical::Timestamp { unit, utc: yes }),
            10 => Some(Logical::Integer {
                bits: u8::try_from(first).ok()?,
                signed: yes,
            }),
            11 => Some(Logical::Null),
            12 => Some(Logical::Json),
            14 => Some(Logical::Uuid),
            15 => Some(Logical::Half),
            _ => None,
        };
        Some(true)
    })?;
    Some(found)
}

/// What a column's values mean, as files said it before.
fn older(converted: i32, scale: i32, precision: i32) -> Option<Logical> {
    let utc = true;
    let integer = |bits: u8, signed: bool| Some(Logical::Integer { bits, signed });
    match converted {
        0 => Some(Logical::Text),
        1 | 2 => Some(Logical::Map),
        3 => Some(Logical::List),
        4 => Some(Logical::Enum),
        5 => Some(Logical::Decimal { scale, precision }),
        6 => Some(Logical::Date),
        7 => Some(Logical::Time { unit: Unit::Millis }),
        8 => Some(Logical::Time { unit: Unit::Micros }),
        9 => Some(Logical::Timestamp {
            unit: Unit::Millis,
            utc,
        }),
        10 => Some(Logical::Timestamp {
            unit: Unit::Micros,
            utc,
        }),
        11..=14 => integer(8 << (converted - 11), false),
        15..=18 => integer(8 << (converted - 15), true),
        19 => Some(Logical::Json),
        21 => Some(Logical::Interval),
        _ => None,
    }
}

fn group(t: &mut Thrift<'_>) -> Option<Group> {
    let mut group = Group::default();
    t.record(|t, id, of| {
        match (id, of) {
            (1, LIST) => group.chunks = t.list(chunk)?,
            (3, _) => group.rows = t.int()?,
            _ => return Some(false),
        }
        Some(true)
    })?;
    Some(group)
}

fn chunk(t: &mut Thrift<'_>) -> Option<Chunk> {
    let mut chunk = Chunk {
        here: true,
        ..Chunk::default()
    };
    let mut told = false;
    t.record(|t, id, of| {
        match (id, of) {
            // Its pages are in another file.
            (1, _) => {
                chunk.here = false;
                return Some(false);
            }
            (3, STRUCT) => {
                told = true;
                column(t, &mut chunk)?;
            }
            _ => return Some(false),
        }
        Some(true)
    })?;
    // One that says nothing of itself is locked away.
    chunk.here &= told;
    Some(chunk)
}

fn column(t: &mut Thrift<'_>, chunk: &mut Chunk) -> Option<()> {
    let (mut data, mut words) = (0, None);
    t.record(|t, id, _| {
        match id {
            4 => chunk.codec = t.i32()?,
            5 => chunk.values = t.int()?,
            7 => chunk.size = u64::try_from(t.int()?).ok()?,
            9 => data = u64::try_from(t.int()?).ok()?,
            11 => words = u64::try_from(t.int()?).ok(),
            _ => return Some(false),
        }
        Some(true)
    })?;
    chunk.start = words.filter(|&at| at > 0 && at < data).unwrap_or(data);
    Some(())
}

/// What a page is, said before it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct PageHead {
    pub of: i32,
    /// Its bytes once unpacked, and as they are in the file.
    pub unpacked: usize,
    pub packed: usize,
    pub values: usize,
    pub encoding: i32,
    /// How its levels are written, where they are part of what is packed.
    pub def_encoding: i32,
    pub rep_encoding: i32,
    /// The bytes of its levels, where they stand before what is packed.
    pub def_bytes: usize,
    pub rep_bytes: usize,
    pub is_packed: bool,
}

/// The head of the page at `t`.
pub(super) fn page_head(t: &mut Thrift<'_>) -> Option<PageHead> {
    let size = |t: &mut Thrift<'_>| usize::try_from(t.i32()?).ok();
    let mut head = PageHead {
        is_packed: true,
        ..PageHead::default()
    };
    t.record(|t, id, of| {
        match (id, of) {
            (1, _) => head.of = t.i32()?,
            (2, _) => head.unpacked = size(t)?,
            (3, _) => head.packed = size(t)?,
            // A page of values, and one of the words others name by number.
            (5 | 7, STRUCT) => t.record(|t, inner, _| {
                match (id, inner) {
                    (_, 1) => head.values = size(t)?,
                    (_, 2) => head.encoding = t.i32()?,
                    (5, 3) => head.def_encoding = t.i32()?,
                    (5, 4) => head.rep_encoding = t.i32()?,
                    // Whether the words are in order, among others.
                    _ => return Some(false),
                }
                Some(true)
            })?,
            (8, STRUCT) => t.record(|t, id, of| {
                match id {
                    1 => head.values = size(t)?,
                    4 => head.encoding = t.i32()?,
                    5 => head.def_bytes = size(t)?,
                    6 => head.rep_bytes = size(t)?,
                    7 => head.is_packed = of == TRUE,
                    _ => return Some(false),
                }
                Some(true)
            })?,
            _ => return Some(false),
        }
        Some(true)
    })?;
    Some(head)
}
