//! Files with a format: how clew keeps what it reads again later.
//!
//! What one clew writes, another reads: a later one after an update, an
//! earlier one when the reader goes back, and both at once where two are
//! open side by side on one data directory. So a file clew keeps for itself,
//! in JSON or TOML, has a format, by number, and one rule holds for all of
//! them:
//!
//! - **This clew's format** is read as it is.
//! - **An earlier one** is brought along a [`Step`] at a time, each turning a
//!   file of one format into the next one's, so it is read however many
//!   versions passed it by. The first write in the new format leaves the
//!   file as it was beside it ([`aside`]).
//! - **A later one** is left alone, as is a file that cannot be read: not
//!   used, and never written over. The reader is told, and what they do
//!   meanwhile is kept for the run ([`edit_file`]).
//! - **A field this clew has no name for** is a later clew's, added without a
//!   new number: it is written back as it was ([`carry`]).
//!
//! A file without a number is of format 1, where every store starts.
//!
//! # Changing what a store holds
//!
//! A field a reader can do without (`#[serde(default)]`) is added as it is:
//! an earlier clew keeps it, and a later one reads the files without it.
//! Anything else — a field renamed or removed, or one whose meaning changed —
//! is a new format: the store's [`Format`] is given the [`Step`] to it, and
//! the number follows. The app's tests hold a sample of every format there
//! has been, and read each for good (`src/app/tests/formats.rs`).
//!
//! The stores a project shares with its team (`.clew/bookmarks.json`,
//! `.clew/notes.json`) follow the same rule through
//! [`statefile::parse_array_store`]. Three stores are read straight into
//! their types, and carry nothing over: the explanations and the search
//! index, which grow large, and the reading trail (`.clew/history.json`),
//! written whole. There, a field an earlier clew must not lose is a new
//! format too.
//!
//! Two files have no number. `config.toml` is changed a key at a time
//! ([`crate::globalconfig`]), so a key never takes another meaning. And
//! `usage.jsonl` is only added to: a line this clew cannot read is passed
//! over, and stays.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::statefile::{self, MAX_STATE_BYTES, StoreError};

/// What turns a file of one format into the next one's; an `Err` says why
/// this one cannot be, and it is left alone as any file that cannot be read.
pub type Step = fn(Value) -> Result<Value, String>;

/// A store's format: where its file says the number, and the way to it from
/// the formats before.
#[derive(Debug, Clone, Copy)]
pub struct Format {
    /// The field that holds the number.
    pub field: &'static str,
    /// The earliest format read. A file of one before it is read as none,
    /// and the next write takes its place.
    pub first: u64,
    /// From `first` to `first + 1`, and so on: their count is what makes the
    /// number, so a new format cannot come without the way to it.
    pub steps: &'static [Step],
    /// The fields a list's records are told apart by, where they have any:
    /// one changed is then the same record, and keeps what a later clew
    /// wrote in it.
    pub told_by: &'static [&'static str],
    /// The most of the file read, and written.
    pub max_bytes: u64,
    /// Whether the file is for the user's eyes alone (0600): it holds keys,
    /// so no error quotes it, and none of it is left aside.
    pub secret: bool,
    /// Whether the file is TOML, and not JSON.
    pub toml: bool,
}

impl Format {
    /// Format 1, its number in `field`.
    pub const fn numbered_in(field: &'static str) -> Format {
        Format {
            field,
            first: 1,
            steps: &[],
            told_by: &[],
            max_bytes: MAX_STATE_BYTES,
            secret: false,
            toml: false,
        }
    }

    /// The format written.
    pub const fn number(&self) -> u64 {
        self.first + self.steps.len() as u64
    }

    /// The number `value` gives, 1 where it gives none, or the refusal of
    /// one later than this clew's.
    fn of(&self, value: &Value) -> Result<u64, StoreError> {
        let found = match value.get(self.field) {
            None => 1,
            Some(number) => number.as_u64().ok_or_else(|| {
                StoreError::Unparseable(format!("its `{}` is not a format's number", self.field))
            })?,
        };
        if found > self.number() {
            return Err(StoreError::NewerSchema {
                found,
                supported: self.number(),
            });
        }
        Ok(found)
    }

    /// Why `text`, which did not read as this store, did not: a later
    /// clew's, if it says so, and otherwise `why`. For a store read straight
    /// into its own types, as the large ones are.
    pub fn refusal(&self, text: &str, why: impl std::fmt::Display) -> StoreError {
        match self.value_of(text).map(|value| self.of(&value)) {
            Ok(Err(later @ StoreError::NewerSchema { .. })) => later,
            _ => StoreError::Unparseable(why.to_string()),
        }
    }

    /// What `text` holds, whatever it is.
    fn value_of(&self, text: &str) -> Result<Value, StoreError> {
        if !self.toml {
            return serde_json::from_str(text).map_err(unparseable);
        }
        toml::from_str(text).map_err(|e| StoreError::Unparseable(statefile::toml_problem(text, &e)))
    }

    /// `value` as the text of a file.
    fn text_from(&self, value: &mut Value) -> std::io::Result<String> {
        if !self.toml {
            return serde_json::to_string(value).map_err(std::io::Error::other);
        }
        drop_nulls(value);
        toml::to_string_pretty(value).map_err(std::io::Error::other)
    }
}

/// Take out what is nothing: TOML has no word for it.
fn drop_nulls(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.retain(|_, value| !value.is_null());
            fields.values_mut().for_each(drop_nulls);
        }
        Value::Array(items) => items.iter_mut().for_each(drop_nulls),
        _ => {}
    }
}

/// A file as read: what this clew makes of it, and the file itself.
#[derive(Debug)]
pub struct Held<T> {
    pub value: T,
    pub original: Original,
}

impl<T: Default> Held<T> {
    /// What there is to change, and the file it is from, for [`write()`]: of no
    /// file, what a store starts as.
    pub fn parts(held: Option<Held<T>>) -> (T, Option<Original>) {
        match held {
            Some(held) => (held.value, Some(held.original)),
            None => (T::default(), None),
        }
    }
}

/// A file as it was read: what [`write()`] needs to lose nothing of it.
#[derive(Debug)]
pub struct Original {
    /// What it holds, in this clew's format, its number apart.
    raw: Value,
    /// What this clew read of that, as it would write it.
    read: Value,
    /// For one of an earlier format: which, and the file's own text.
    was: Option<(u64, String)>,
}

fn unparseable(e: serde_json::Error) -> StoreError {
    StoreError::Unparseable(e.to_string())
}

/// What `text` holds, brought to this clew's format; `None` for an empty
/// file and for one of a format before the first one read.
pub fn parse<T: Serialize + DeserializeOwned>(
    text: &str,
    format: &Format,
) -> Result<Option<Held<T>>, StoreError> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let mut raw = format.value_of(text)?;
    let number = format.of(&raw)?;
    if number < format.first {
        return Ok(None);
    }
    if let Some(fields) = raw.as_object_mut() {
        fields.remove(format.field);
    }
    for step in &format.steps[(number - format.first) as usize..] {
        raw = step(raw).map_err(StoreError::Unparseable)?;
    }
    let value: T = serde_json::from_value(raw.clone()).map_err(|e| match format.secret {
        // The error's own words quote what does not fit.
        true => StoreError::Unparseable("its contents are not what Clew keeps there".into()),
        false => unparseable(e),
    })?;
    let read = serde_json::to_value(&value).map_err(unparseable)?;
    let was = (number < format.number()).then(|| (number, text.to_string()));
    Ok(Some(Held {
        value,
        original: Original { raw, read, was },
    }))
}

/// The file at `path` as this clew reads it ([`parse`]): `None` where there
/// is none.
pub fn read<T: Serialize + DeserializeOwned>(
    path: &Path,
    format: &Format,
) -> Result<Option<Held<T>>, StoreError> {
    match statefile::read_capped_checked(path, format.max_bytes) {
        Ok(Some(text)) => parse(&text, format),
        Ok(None) => Ok(None),
        Err(e) => Err(StoreError::Refused(e)),
    }
}

/// What the file at `path` holds, and what a store starts as where there is
/// none; or the file, and why it must be left alone.
pub fn read_or_default<T: Serialize + DeserializeOwned + Default>(
    path: PathBuf,
    format: &Format,
) -> Result<T, (PathBuf, StoreError)> {
    match read(&path, format) {
        Ok(held) => Ok(Held::parts(held).0),
        Err(why) => Err((path, why)),
    }
}

/// `value` as the text of a file, in place of `original`: with its number,
/// and with what a later clew wrote there carried over.
pub fn text_of<T: Serialize + DeserializeOwned>(
    value: &T,
    original: Option<&Original>,
    format: &Format,
) -> std::io::Result<String> {
    let plain = serde_json::to_value(value).map_err(std::io::Error::other)?;
    let mut out = plain.clone();
    if let Some(original) = original {
        carry(&original.raw, &original.read, &mut out, format.told_by);
        // Only where the file still reads as `value`: what is carried must
        // never make one this clew could not read again.
        let reads = out == plain
            || serde_json::from_value::<T>(out.clone())
                .and_then(|again| serde_json::to_value(&again))
                .is_ok_and(|again| again == plain);
        if !reads {
            out = plain;
        }
    }
    if let Some(fields) = out.as_object_mut() {
        fields.insert(format.field.to_string(), format.number().into());
    }
    format.text_from(&mut out)
}

/// Write `value` to `path`, in place of `original`, the file as it was read
/// (under the same lock): nothing, where that is what it read. One of an
/// earlier format is first left beside it.
pub fn write<T: Serialize + DeserializeOwned>(
    path: &Path,
    value: &T,
    original: Option<&Original>,
    format: &Format,
) -> std::io::Result<()> {
    if let Some(original) = original
        && original.read == serde_json::to_value(value).map_err(std::io::Error::other)?
    {
        return Ok(());
    }
    let text = text_of(value, original, format)?;
    if text.len() as u64 > format.max_bytes {
        let size = text.len() / (1024 * 1024);
        let said = format!("it would be too large to be read again ({size} MiB)");
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, said));
    }
    let put = match format.secret {
        true => statefile::write_atomic_secret,
        false => statefile::write_atomic,
    };
    if let Some((number, was)) = original.and_then(|o| o.was.as_ref())
        && !format.secret
    {
        put(&aside(path, *number), was.as_bytes())?;
    }
    put(path, text.as_bytes())
}

/// Where the file at `path` is left as it was in format `number`:
/// `overview.json` at `overview.format-2.json`.
pub fn aside(path: &Path, number: u64) -> PathBuf {
    let part = |part: Option<&OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let (stem, kind) = (part(path.file_stem()), part(path.extension()));
    path.with_file_name(format!("{stem}.format-{number}.{kind}"))
}

/// Carry over to `now`, about to be written, what the file `held` that this
/// clew has no name for: what is not in `read`, which is what it read of the
/// file. What it knows, and changed or took out, is as `now` has it.
///
/// In a list, a record is the one it equals, or the one the fields of
/// `told_by` say it is; nothing is carried to a record there was not.
pub fn carry(held: &Value, read: &Value, now: &mut Value, told_by: &[&str]) {
    match (held, read, now) {
        (Value::Object(held), Value::Object(read), Value::Object(now)) => {
            for (name, held) in held {
                match (read.get(name), now.get_mut(name)) {
                    (Some(read), Some(now)) => carry(held, read, now, told_by),
                    (None, None) => {
                        now.insert(name.clone(), held.clone());
                    }
                    _ => {}
                }
            }
        }
        (Value::Array(held), Value::Array(read), Value::Array(now)) if held.len() == read.len() => {
            let mut taken = vec![false; read.len()];
            for (place, now) in now.iter_mut().enumerate() {
                // Where it stands first: most lists change at an end.
                let from = place.min(read.len());
                let places = (from..read.len()).chain(0..from);
                let left: Vec<usize> = places.filter(|&i| !taken[i]).collect();
                let find = |is: &dyn Fn(&Value) -> bool| left.iter().find(|&&i| is(&read[i]));
                let same = find(&|read| *read == *now)
                    .or_else(|| find(&|read| is_record(read, now, told_by)));
                if let Some(&i) = same {
                    taken[i] = true;
                    carry(&held[i], &read[i], now, told_by);
                }
            }
        }
        _ => {}
    }
}

/// Whether `a` and `b` are one record, by the fields records are told apart
/// by: alike in all of them, and with one at least.
fn is_record(a: &Value, b: &Value, told_by: &[&str]) -> bool {
    told_by.iter().any(|field| a.get(field).is_some())
        && told_by.iter().all(|field| a.get(field) == b.get(field))
}

/// What is kept in a file of its own in a project's folder of clew's data
/// ([`crate::derived::dir`]).
pub trait Kept: Serialize + DeserializeOwned {
    const FILE: &'static str;
    const FORMAT: Format;
}

/// What is kept in `dir`: `None` where nothing is, and why not where there
/// is a file this clew must leave alone.
pub fn load<T: Kept>(dir: &Path) -> Result<Option<T>, StoreError> {
    Ok(read::<T>(&dir.join(T::FILE), &T::FORMAT)?.map(|held| held.value))
}

/// One change at a time across this process's windows; the file's lock
/// extends it to other clew processes.
static EDIT: Mutex<()> = Mutex::new(());

/// Apply `change` to what is kept in `dir` as it is now, write the result,
/// and return it for the caller to go on with ([`edit_file`]).
pub fn edit<T: Kept + Default>(
    dir: &Path,
    mine: T,
    change: impl FnOnce(&mut T),
) -> (T, std::io::Result<()>) {
    match crate::derived::ensure_private_dir(dir) {
        Ok(()) => edit_file(&dir.join(T::FILE), &T::FORMAT, mine, change),
        Err(e) => unwritten(mine, change, e),
    }
}

/// Apply `change` to the file at `path` as it is now, write the result, and
/// return it: a window reads a store once, and one that wrote its own copy
/// whole dropped what another had added since.
///
/// Where the file must be left alone, or cannot be locked, the change is
/// made to `mine`, the caller's own copy, and nothing is written; where it
/// cannot be written, the result is returned all the same. Either way the
/// `Err` says why it is not kept.
pub fn edit_file<T: Serialize + DeserializeOwned + Default>(
    path: &Path,
    format: &Format,
    mine: T,
    change: impl FnOnce(&mut T),
) -> (T, std::io::Result<()>) {
    // Poisoning only means an earlier caller panicked; the file is read
    // again here, so there is nothing to inherit.
    let _serialized = EDIT.lock().unwrap_or_else(PoisonError::into_inner);
    let held = statefile::lock(path).and_then(|lock| {
        // A project's own store (`.clew/`): an edit a crashed server left
        // pending is settled before this one replaces what it was made to.
        statefile::settle_pending_edit(path)?;
        Ok((lock, read::<T>(path, format)?))
    });
    match held {
        // The lock is held until the write is done.
        Ok((_lock, held)) => {
            let (mut now, original) = Held::parts(held);
            change(&mut now);
            let written = write(path, &now, original.as_ref(), format);
            (now, written)
        }
        Err(e) => unwritten(mine, change, e),
    }
}

/// The change made to the caller's own copy alone, and why.
fn unwritten<T>(
    mut mine: T,
    change: impl FnOnce(&mut T),
    why: std::io::Error,
) -> (T, std::io::Result<()>) {
    change(&mut mine);
    (mine, Err(why))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use serde::Deserialize;

    /// A made-up store, as its third format has it. Its first held names
    /// alone; its second, a record for each; its third calls the name a
    /// title.
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    struct Shelf {
        books: Vec<Book>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<String>,
    }

    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    struct Book {
        id: u64,
        title: String,
        #[serde(default)]
        pages: Vec<Page>,
    }

    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    struct Page {
        text: String,
    }

    fn names_to_books(mut old: Value) -> Result<Value, String> {
        let names = old["books"].take();
        let names = names.as_array().ok_or("no list of names")?;
        let books = names.iter().enumerate();
        let books = books.map(|(i, name)| serde_json::json!({"id": i + 1, "name": name}));
        old["books"] = books.collect();
        Ok(old)
    }

    fn name_to_title(mut old: Value) -> Result<Value, String> {
        for book in old["books"].as_array_mut().ok_or("no books")? {
            let book = book.as_object_mut().ok_or("not a book")?;
            let name = book.remove("name").ok_or("a book with no name")?;
            book.insert("title".into(), name);
        }
        Ok(old)
    }

    impl Kept for Shelf {
        const FILE: &'static str = "shelf.json";
        const FORMAT: Format = Format {
            steps: &[names_to_books, name_to_title],
            told_by: &["id"],
            ..Format::numbered_in("format")
        };
    }

    fn book(id: u64, title: &str) -> Book {
        Book {
            id,
            title: title.into(),
            pages: Vec::new(),
        }
    }

    fn put(dir: &Path, text: &str) -> PathBuf {
        let path = dir.join(Shelf::FILE);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn on_disk(path: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// The number is the first format's and one for each step, and it is
    /// written with what is kept, which reads back as it was.
    #[test]
    fn what_is_kept_reads_back_with_its_number() {
        let dir = TempDir::new("kept-round");
        assert_eq!(Shelf::FORMAT.number(), 3);
        assert_eq!(load::<Shelf>(&dir).unwrap(), None);
        let (shelf, saved) = edit(&dir, Shelf::default(), |s| s.books.push(book(1, "Emma")));
        saved.unwrap();
        assert_eq!(load::<Shelf>(&dir).unwrap(), Some(shelf));
        assert_eq!(on_disk(&dir.join(Shelf::FILE))["format"], 3);
    }

    /// A file of each earlier format is read as this one, the first with no
    /// number in it; the file as it was is beside the new one once that is
    /// written, and reading alone changes nothing.
    #[test]
    fn an_earlier_format_is_brought_along() {
        let first = r#"{"books": ["Emma", "Dune"]}"#;
        let second =
            r#"{"format": 2, "books": [{"id": 1, "name": "Emma"}, {"id": 2, "name": "Dune"}]}"#;
        for (number, text) in [(1, first), (2, second)] {
            let dir = TempDir::new("kept-earlier");
            let path = put(&dir, text);
            let read = load::<Shelf>(&dir).unwrap().unwrap();
            assert_eq!(read.books, [book(1, "Emma"), book(2, "Dune")]);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "only read");

            let (_, saved) = edit(&dir, Shelf::default(), |s| s.place = Some("hall".into()));
            saved.unwrap();
            let was = dir.join(format!("shelf.format-{number}.json"));
            assert_eq!(std::fs::read_to_string(&was).unwrap(), text, "as it was");
            let read = load::<Shelf>(&dir).unwrap().unwrap();
            assert_eq!(read.books, [book(1, "Emma"), book(2, "Dune")]);
            assert_eq!(read.place.as_deref(), Some("hall"));

            // Written again, in its own format by now: nothing more is left.
            let (_, saved) = edit(&dir, Shelf::default(), |s| s.books.clear());
            saved.unwrap();
            assert_eq!(std::fs::read_to_string(&was).unwrap(), text);
            let left = std::fs::read_dir(&*dir).unwrap().flatten();
            let left = left.filter(|e| e.file_name().to_string_lossy().contains("format"));
            assert_eq!(left.count(), 1);
        }
    }

    /// A later clew's file, one that is damaged, and one no step can bring
    /// along are left byte for byte as they are; what is changed meanwhile
    /// is changed in the caller's own copy.
    #[test]
    fn a_file_that_cannot_be_used_is_left_alone() {
        let later = r#"{"format": 4, "shelves": [["Emma"]]}"#;
        let cases = [
            (later, "was written by a newer Clew"),
            (r#"{"format": 3, "books": [{"id": 1,"#, "cannot be parsed"),
            (
                r#"{"format": 3, "books": "none"}"#,
                "cannot be parsed: invalid type",
            ),
            (
                r#"{"format": "three", "books": []}"#,
                "cannot be parsed: its `format` is not",
            ),
            (
                r#"{"format": 2, "books": [{"id": 1}]}"#,
                "cannot be parsed: a book with no name",
            ),
        ];
        for (text, why) in cases {
            let dir = TempDir::new("kept-unused");
            let path = put(&dir, text);
            let refused = load::<Shelf>(&dir).unwrap_err().to_string();
            assert!(refused.starts_with(why), "{text}: {refused}");
            let mine = Shelf {
                books: vec![book(7, "Mine")],
                place: None,
            };
            let (now, saved) = edit(&dir, mine, |s| s.books.push(book(8, "More")));
            assert_eq!(now.books, [book(7, "Mine"), book(8, "More")]);
            let refused = saved.unwrap_err();
            assert!(statefile::is_refusal(&refused), "{refused:?}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "untouched");
        }
        let dir = TempDir::new("kept-newer");
        put(&dir, later);
        assert!(matches!(
            load::<Shelf>(&dir),
            Err(StoreError::NewerSchema {
                found: 4,
                supported: 3
            })
        ));
    }

    /// Nothing in an empty file is worth leaving it for, nor in one of a
    /// format before the first one read.
    #[test]
    fn an_empty_file_and_one_from_before_the_first_format_are_none() {
        #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
        struct Second {
            n: u64,
        }
        impl Kept for Second {
            const FILE: &'static str = "shelf.json";
            const FORMAT: Format = Format {
                first: 2,
                ..Format::numbered_in("format")
            };
        }
        for text in ["", "  \n", r#"{"markdown": "old"}"#, r#"{"format": 1}"#] {
            let dir = TempDir::new("kept-none");
            let path = put(&dir, text);
            assert_eq!(load::<Second>(&dir).unwrap(), None, "{text:?}");
            let (_, saved) = edit(&dir, Second::default(), |s| s.n = 5);
            saved.unwrap();
            assert_eq!(on_disk(&path), serde_json::json!({"format": 2, "n": 5}));
        }
    }

    /// What a later clew added is kept wherever it stands: on the file, on a
    /// record changed here, on one moved, and on one inside another. It goes
    /// with its record, and never to another.
    #[test]
    fn what_this_clew_has_no_name_for_is_kept() {
        let dir = TempDir::new("kept-unknown");
        let path = put(
            &dir,
            r#"{"format": 3, "theme": {"dark": true}, "place": "hall", "books": [
                {"id": 1, "title": "Emma", "stars": 5, "pages": [
                    {"text": "a", "marked": true}, {"text": "b", "marked": false}]},
                {"id": 2, "title": "Dune", "stars": 4, "pages": []},
                {"id": 3, "title": "Ulysses", "stars": 3, "pages": []}]}"#,
        );
        let (_, saved) = edit(&dir, Shelf::default(), |shelf| {
            // One renamed and a page taken out of it, one gone, one new at
            // the front, and a field this clew knows emptied.
            shelf.books[0].title = "Emma, a novel".into();
            shelf.books[0].pages.remove(0);
            shelf.books.remove(1);
            shelf.books.insert(0, book(9, "New"));
            shelf.place = None;
        });
        saved.unwrap();
        let now = on_disk(&path);
        assert_eq!(now["theme"]["dark"], true);
        assert_eq!(now.get("place"), None, "taken out here, and not put back");
        let books = now["books"].as_array().unwrap();
        let stars: Vec<_> = books.iter().map(|b| b.get("stars").cloned()).collect();
        assert_eq!(stars, [None, Some(5.into()), Some(3.into())]);
        assert_eq!(books[1]["title"], "Emma, a novel");
        assert_eq!(
            books[1]["pages"],
            serde_json::json!([{"text": "b", "marked": false}])
        );
    }

    /// What a step moves keeps what a later clew wrote in it, too.
    #[test]
    fn what_is_unknown_is_kept_through_the_steps() {
        let dir = TempDir::new("kept-unknown-step");
        let path = put(
            &dir,
            r#"{"format": 2, "books": [{"id": 1, "name": "Emma", "stars": 5}]}"#,
        );
        let (_, saved) = edit(&dir, Shelf::default(), |s| s.books[0].title.push('!'));
        saved.unwrap();
        let books = &on_disk(&path)["books"];
        assert_eq!(
            *books,
            serde_json::json!([{"id": 1, "title": "Emma!", "stars": 5, "pages": []}])
        );
    }

    /// Nothing is carried over that would leave a file this clew could not
    /// read again: here a name the store reads two ways, which makes two of
    /// one field.
    #[test]
    fn what_is_written_always_reads_again() {
        #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
        struct Aliased {
            #[serde(alias = "label")]
            name: String,
        }
        impl Kept for Aliased {
            const FILE: &'static str = "shelf.json";
            const FORMAT: Format = Format::numbered_in("format");
        }
        let dir = TempDir::new("kept-reads");
        let path = put(&dir, r#"{"label": "old"}"#);
        let (_, saved) = edit(&dir, Aliased::default(), |a| a.name.push_str(" one"));
        saved.unwrap();
        assert_eq!(
            on_disk(&path),
            serde_json::json!({"format": 1, "name": "old one"})
        );
    }

    /// A store of strict types takes no field it does not know: the file is
    /// left alone, as a later clew's of another format is.
    #[test]
    fn a_strict_store_refuses_what_it_does_not_know() {
        #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Strict {
            n: u64,
        }
        impl Kept for Strict {
            const FILE: &'static str = "shelf.json";
            const FORMAT: Format = Format::numbered_in("version");
        }
        let dir = TempDir::new("kept-strict");
        put(&dir, r#"{"version": 1, "n": 2}"#);
        assert_eq!(load::<Strict>(&dir).unwrap(), Some(Strict { n: 2 }));
        let text = r#"{"version": 1, "n": 2, "m": 3}"#;
        let path = put(&dir, text);
        let (_, saved) = edit(&dir, Strict::default(), |s| s.n = 9);
        assert!(saved.unwrap_err().to_string().contains("unknown field `m`"));
        assert_eq!(std::fs::read_to_string(path).unwrap(), text);
    }

    /// One that would be too large to read again is not written.
    #[test]
    fn a_file_too_large_to_read_is_not_written() {
        let small = Format {
            max_bytes: 40,
            ..Format::numbered_in("format")
        };
        let dir = TempDir::new("kept-large");
        let path = dir.join("list.json");
        write(&path, &vec![1, 2, 3], None, &small).unwrap();
        let before = std::fs::read_to_string(&path).unwrap();
        assert_eq!(before, "[1,2,3]", "no fields, no number");
        let long: Vec<u32> = (0..40).collect();
        let refused = write(&path, &long, None, &small).unwrap_err();
        assert!(refused.to_string().contains("too large to be read again"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    }

    /// A file of keys is the user's alone to read; nothing of it is left
    /// beside one of a later format, where a key given back would stay; and
    /// what is wrong with it is said without what is in it.
    #[test]
    fn a_secret_file_is_the_users_alone() {
        fn same(old: Value) -> Result<Value, String> {
            Ok(old)
        }
        type Keys = std::collections::BTreeMap<String, String>;
        let secret = Format {
            steps: &[same],
            secret: true,
            ..Format::numbered_in("format")
        };
        let dir = TempDir::new("kept-secret");
        let path = put(&dir, r#"{"key": "k-1"}"#);
        let held = read::<Keys>(&path, &secret).unwrap().unwrap();
        let mut keys = held.value;
        keys.clear();
        write(&path, &keys, Some(&held.original), &secret).unwrap();
        assert_eq!(on_disk(&path), serde_json::json!({"format": 2}));
        assert!(!aside(&path, 1).exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        for text in [r#"{"key": k-1}"#, r#"{"key": {"of": "k-1"}}"#, r#"["k-1"]"#] {
            put(&dir, text);
            let refused = read::<Keys>(&path, &secret).unwrap_err().to_string();
            assert!(refused.starts_with("cannot be parsed: "), "{refused}");
            assert!(!refused.contains("k-1"), "{refused}");
        }
    }

    /// The rule holds for TOML as it does for JSON: its number, what a later
    /// clew added, and what must be left alone.
    #[test]
    fn a_toml_file_is_kept_by_the_same_rule() {
        #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
        struct Hosts {
            #[serde(default)]
            host: Vec<Host>,
            #[serde(default)]
            last: Option<String>,
        }
        #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
        struct Host {
            name: String,
            #[serde(default)]
            port: Option<u16>,
        }
        const FORMAT: Format = Format {
            told_by: &["name"],
            toml: true,
            ..Format::numbered_in("format")
        };
        let dir = TempDir::new("kept-toml");
        let path = dir.join("hosts.toml");
        std::fs::write(
            &path,
            "# The hosts.\nzone = \"eu\"\n\n[[host]]\nname = \"a\"\nport = 22\ncolour = \"red\"\n\n\
             [[host]]\nname = \"b\"\n\n[later]\nsince = 5\n",
        )
        .unwrap();
        let change = |hosts: &mut Hosts| hosts.host[0].port = None;
        let (hosts, saved) = edit_file(&path, &FORMAT, Hosts::default(), change);
        saved.unwrap();
        let again = read::<Hosts>(&path, &FORMAT).unwrap().unwrap().value;
        assert_eq!(again, hosts);
        let text = std::fs::read_to_string(&path).unwrap();
        let now: Value = toml::from_str(&text).unwrap();
        assert_eq!(
            now,
            serde_json::json!({
                "format": 1, "zone": "eu", "later": {"since": 5},
                "host": [{"name": "a", "colour": "red"}, {"name": "b"}],
            })
        );
        for (text, why) in [
            (
                "format = 2\nhosts = [\"a\"]\n",
                "was written by a newer Clew",
            ),
            ("last = \"a\"\n[[host]\n", "cannot be parsed: "),
        ] {
            std::fs::write(&path, text).unwrap();
            let refused = read::<Hosts>(&path, &FORMAT).unwrap_err().to_string();
            assert!(refused.starts_with(why), "{refused}");
            assert!(!refused.contains('\n'), "{refused}");
            let (_, saved) = edit_file(&path, &FORMAT, Hosts::default(), |h| h.last = None);
            assert!(saved.is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        }
        let damaged = read::<Hosts>(&path, &FORMAT).unwrap_err().to_string();
        assert!(damaged.ends_with(" at line 2"), "{damaged}");
        assert_eq!(aside(&path, 1), dir.join("hosts.format-1.toml"));
    }

    /// A change that changes nothing writes nothing: the file stays as it
    /// was, spaces and all.
    #[test]
    fn nothing_changed_is_nothing_written() {
        let dir = TempDir::new("kept-same");
        let text = r#"{ "books": [ {"id": 1, "name": "Emma"} ], "format": 2 }"#;
        let path = put(&dir, text);
        let (shelf, saved) = edit(&dir, Shelf::default(), |s| {
            s.books.retain(|b| b.id != 7);
        });
        saved.unwrap();
        assert_eq!(shelf.books, [book(1, "Emma")]);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        assert!(!aside(&path, 2).exists());
    }

    /// Two changes at once each keep the other's: the file is read again
    /// under the lock.
    #[test]
    fn changes_at_once_are_all_kept() {
        let dir = TempDir::new("kept-at-once");
        std::thread::scope(|scope| {
            for id in 0..8 {
                let dir = &dir;
                scope.spawn(move || {
                    let (_, saved) = edit(dir, Shelf::default(), |s| s.books.push(book(id, "one")));
                    saved.unwrap();
                });
            }
        });
        let shelf = load::<Shelf>(&dir).unwrap().unwrap();
        let mut ids: Vec<u64> = shelf.books.iter().map(|b| b.id).collect();
        ids.sort();
        assert_eq!(ids, (0..8).collect::<Vec<_>>());
    }
}
