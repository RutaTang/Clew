//! The architecture of a project of texts — a book, a thesis, a paper: the
//! documents, the parts and chapters they are made of in the order they are
//! read, and what sets them: their commands, their styles, the works they
//! cite.
//!
//! A program's folders say what its parts are for; a text's say little, and
//! often there are none: a book is a file a chapter. So what most of the
//! text is in is opened at once, and its chapters are boxes of their own —
//! or the parts the book itself puts them in.

use clew_core::highlight::Lang;

use super::*;

/// A source file: its path, and its language.
type Source<'a> = (&'a str, &'static str);

/// The most boxes one level of a text draws, the rest as one.
const MOST: usize = 26;

/// The most files beside the chapters that are a box each: past them they
/// are one, named by the document among them.
const MOST_BESIDE: usize = 8;

/// How much of the text, in hundredths, is most of it.
const MOSTLY: usize = 60;

/// Whether `sources` — a project's files, or a part's of one — are a text:
/// more of them a document's files than code's, and text in many of those.
/// Not a package for documents to load: that is read as code's is.
pub(super) fn are(inputs: &Inputs<'_>, sources: &[Source<'_>]) -> bool {
    let of_documents = sources
        .iter()
        .filter(|(_, lang)| is_documents(lang))
        .count();
    let is_code = |lang: &str| clew_core::highlight::is_code(lang) && !is_documents(lang);
    let of_code = sources.iter().filter(|(_, lang)| is_code(lang)).count();
    let packaged = |rel: &str| {
        let mut manifests = inputs
            .files
            .iter()
            .filter(|file| base(file) == "typst.toml");
        manifests.any(|file| within(rel, parent(file)))
    };
    let texts = texts(inputs, sources);
    texts > 0
        && texts * 3 >= of_documents
        && of_documents >= of_code
        && !sources.iter().all(|(rel, _)| packaged(rel))
}

/// How many of `sources` hold a text.
fn texts(inputs: &Inputs<'_>, sources: &[Source<'_>]) -> usize {
    sources
        .iter()
        .filter(|(rel, _)| is_read(inputs, rel))
        .count()
}

/// Whether the file at `rel` holds a text.
fn is_read(inputs: &Inputs<'_>, rel: &str) -> bool {
    inputs
        .texts
        .get(rel)
        .is_some_and(|text| text.place.is_some())
}

/// Whether `lang` is one documents are written in.
fn is_documents(lang: &str) -> bool {
    Lang::from_key(lang).is_some_and(Lang::is_document)
}

/// A file, or a folder, that is a box of its own.
struct Piece<'a> {
    name: String,
    rel: String,
    sources: Vec<Source<'a>>,
    /// The files and folders of a book's part.
    gathers: Vec<String>,
}

impl<'a> Piece<'a> {
    fn file(source: Source<'a>) -> Piece<'a> {
        Piece {
            name: base(source.0).to_string(),
            rel: source.0.to_string(),
            sources: vec![source],
            gathers: Vec::new(),
        }
    }

    /// Its texts, as they are read.
    fn texts<'t>(&self, inputs: &'t Inputs<'_>) -> Vec<(&'a str, &'t Text)> {
        let texts = self.sources.iter().map(|(rel, _)| *rel);
        let texts = texts.filter(|rel| is_read(inputs, rel));
        let mut texts: Vec<_> = texts
            .filter_map(|rel| Some((rel, inputs.texts.get(rel)?)))
            .collect();
        texts.sort_by_key(|(_, text)| text.place);
        texts
    }

    /// Where it is read, what holds no text after all that do.
    fn place(&self, inputs: &Inputs<'_>) -> usize {
        self.texts(inputs)
            .first()
            .and_then(|(_, text)| text.place)
            .unwrap_or(usize::MAX)
    }

    /// The part of the document it is in, of one that is of one.
    fn part<'t>(&self, inputs: &'t Inputs<'_>) -> &'t str {
        self.texts(inputs)
            .first()
            .map_or("", |(_, text)| text.part.as_str())
    }

    fn is_file(&self) -> bool {
        matches!(self.sources.as_slice(), [(only, _)] if *only == self.rel)
    }

    /// What it is.
    fn kind(&self, inputs: &Inputs<'_>) -> Option<Kind> {
        let texts = self.texts(inputs);
        let is_one = |rel: &str| inputs.texts.get(rel).is_some_and(|text| text.document);
        let document = self.sources.iter().any(|(rel, _)| is_one(rel));
        let document = document.then_some(Kind::Document);
        if !self.gathers.is_empty() {
            return None;
        }
        if self.is_file() {
            let (rel, lang) = self.sources[0];
            let sets = texts.is_empty().then(|| kind_of_file(inputs, rel, lang));
            return document.or(sets);
        }
        if let Some(kind) = folder(&self.name) {
            return Some(kind);
        }
        if !self.sources.iter().any(|(_, lang)| is_documents(lang)) {
            return Some(Kind::Tooling);
        }
        if document.is_some() || !texts.is_empty() {
            return document;
        }
        let mut kinds: Vec<Kind> = self
            .sources
            .iter()
            .map(|(rel, lang)| kind_of_file(inputs, rel, lang))
            .collect();
        kinds.dedup();
        Some(if let [only] = kinds[..] {
            only
        } else {
            Kind::Utilities
        })
    }

    /// What it is for: the title of its text; of several, of the one that
    /// takes in the others, else what its folder says of itself, else each
    /// one's.
    fn about(&self, inputs: &Inputs<'_>) -> Option<String> {
        let texts = self.texts(inputs);
        let title = |text: &(&str, &Text)| text.1.title.clone();
        let says = |rel: &str| {
            let text = (inputs.read)(rel)?;
            provided(&text).or_else(|| headed(rel, &text))
        };
        if texts.is_empty() {
            let file = self.sources.first().filter(|_| self.is_file());
            let folder = || folder_about(inputs, &self.rel, &self.sources);
            return file.map_or_else(folder, |(rel, _)| says(rel));
        }
        if let [only] = texts[..] {
            return title(&only).or_else(|| says(only.0));
        }
        if self.gathers.is_empty() {
            let said = head(inputs, &self.rel, &texts).and_then(|head| title(&head));
            if let Some(said) = said.or_else(|| folder_about(inputs, &self.rel, &self.sources)) {
                return Some(said);
            }
        }
        // (A chapter in files of its own is said by the one it begins with.)
        let mut dirs = HashSet::new();
        let each = texts.iter().filter(|(rel, _)| {
            let own = self.gathers.iter().find(|held| within(rel, held));
            own.is_none_or(|held| dirs.insert(held))
        });
        let titles: Vec<String> = each.filter_map(title).collect();
        (!titles.is_empty()).then(|| titles.join(", "))
    }
}

/// The text of `texts`, the folder `dir`'s, that takes in the others: the
/// one none of them takes in; of several, the one taken in from elsewhere,
/// or the one in `dir` itself. None where it holds documents that have
/// nothing to do with each other.
fn head<'a, 't>(
    inputs: &Inputs<'_>,
    dir: &str,
    texts: &[(&'a str, &'t Text)],
) -> Option<(&'a str, &'t Text)> {
    let held: HashSet<&str> = texts.iter().map(|(rel, _)| *rel).collect();
    let mut taking: HashSet<&str> = HashSet::new();
    let mut taken: HashSet<&str> = HashSet::new();
    let mut read: HashSet<&str> = HashSet::new();
    for (from, to) in inputs.imports.iter().filter(|(from, to)| from != to) {
        match (held.contains(from.as_str()), held.contains(to.as_str())) {
            (true, true) => {
                taking.insert(from);
                taken.insert(to);
            }
            (false, true) => {
                read.insert(to);
            }
            _ => {}
        }
    }
    let heads = texts
        .iter()
        .filter(|(rel, text)| !taken.contains(rel) && (text.document || taking.contains(rel)));
    let heads: Vec<_> = heads.copied().collect();
    let read: Vec<_> = heads
        .iter()
        .copied()
        .filter(|(rel, _)| read.contains(rel))
        .collect();
    let here: Vec<_> = heads
        .iter()
        .copied()
        .filter(|(rel, _)| parent(rel) == dir)
        .collect();
    match (&heads[..], &read[..], &here[..]) {
        ([only], ..) | (_, [only], _) | (.., [only]) => Some(*only),
        _ => None,
    }
}

/// What a folder of a text's project is, by its name. (Others mean nothing
/// of the kind they do among code: a logic book's `proofs/`, its `models/`.)
fn folder(name: &str) -> Option<Kind> {
    let name = name.to_ascii_lowercase();
    if name.starts_with('.') {
        return Some(Kind::Tooling);
    }
    Some(match name.trim_start_matches('_') {
        "style" | "styles" | "theme" | "themes" | "sty" | "cls" | "class" | "classes" => {
            Kind::Styles
        }
        "figure" | "figures" | "fig" | "figs" | "image" | "images" | "img" | "imgs" | "assets"
        | "graphics" | "plots" | "diagrams" | "tikz" | "pgf" | "fonts" | "logos" => Kind::Assets,
        "bib" | "bibliography" | "references" | "refs" => Kind::Bibliography,
        "macros" | "commands" => Kind::Macros,
        "config" | "configs" | "setup" | "settings" | "preamble" => Kind::Config,
        "lib" | "libs" | "util" | "utils" | "helpers" | "common" | "shared" => Kind::Utilities,
        "test" | "tests" => Kind::Tests,
        "example" | "examples" | "demo" | "demos" | "sample" | "samples" | "template"
        | "templates" => Kind::Examples,
        "doc" | "docs" | "manual" => Kind::Docs,
        "script" | "scripts" | "tool" | "tools" | "build" | "ci" => Kind::Tooling,
        "vendor" | "vendored" | "third_party" | "third-party" | "external" => Kind::Vendored,
        _ => return None,
    })
}

/// What a file with no text of its own is.
fn kind_of_file(inputs: &Inputs<'_>, rel: &str, lang: &str) -> Kind {
    let name = base(rel).to_ascii_lowercase();
    let sets = ["template", "style", "theme", "conf"]
        .iter()
        .any(|word| name.contains(word));
    let defines = inputs.texts.get(rel).is_some_and(|text| text.commands);
    let is_text = name.ends_with(".tex") || name.ends_with(".ltx");
    match lang {
        "bibtex" => Kind::Bibliography,
        // (One that defines none sets a page, or chooses how all are set.)
        "latex" if is_text && defines => Kind::Macros,
        "latex" => Kind::Styles,
        "typst" if sets => Kind::Styles,
        "typst" => Kind::Utilities,
        _ => Kind::Tooling,
    }
}

/// What a class or a package says it is:
/// `\ProvidesPackage{thesis}[2024/01/01 v1.2 Our theses]`.
fn provided(text: &str) -> Option<String> {
    let at = ["\\ProvidesClass{", "\\ProvidesPackage{"]
        .iter()
        .find_map(|by| text.find(by))?;
    let (_, after) = text[at..].split_once('}')?;
    let (said, _) = after.trim_start().strip_prefix('[')?.split_once(']')?;
    let dated = |word: &str| {
        let word = word.trim_start_matches(['v', 'V']);
        word.starts_with(|c: char| c.is_ascii_digit())
            && word
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/-.".contains(c))
    };
    let words: Vec<&str> = said
        .split_whitespace()
        .skip_while(|word| dated(word))
        .collect();
    let plain = words.iter().all(|word| !word.contains(['\\', '{', '#']));
    (words.len() > 1 && plain).then(|| words.join(" "))
}

/// What the comment a file begins with says it is: its first words that are
/// more than the file's own name, a line of signs or a notice of whose it
/// is. Nothing, where they are code put aside.
fn headed(rel: &str, text: &str) -> Option<String> {
    let mark = match rel.rsplit_once('.')?.1 {
        "tex" | "ltx" | "sty" | "cls" => '%',
        "typ" => '/',
        _ => return None,
    };
    let stem = base(rel).rsplit_once('.').map_or("", |(stem, _)| stem);
    let mut said: Vec<&str> = Vec::new();
    for line in text.lines().take(MOST_HEADER) {
        let line = line.trim();
        // (`% Macros` and `// Macros`: one slash begins no comment.)
        let is_comment = line.starts_with(mark) && (mark == '%' || line.starts_with("//"));
        let before_it = line.is_empty() && said.is_empty();
        if !is_comment && !before_it {
            break;
        }
        let words = line.trim_matches(|c: char| c == mark || "!*=-~#_+".contains(c) || c == ' ');
        // (The name it had, as often as the one it has.)
        let a_file = [".tex", ".ltx", ".sty", ".cls", ".typ"]
            .iter()
            .any(|end| words.ends_with(end))
            && !words.contains(' ');
        let itself = a_file || words.eq_ignore_ascii_case(stem);
        let for_tools = words.starts_with("TEX ") || line.contains("-*-");
        if words.is_empty() || itself || for_tools {
            if said.is_empty() {
                continue;
            }
            break;
        }
        said.push(words);
        // (A heading in signs is a line by itself.)
        if line.len() > 2 && line.ends_with(mark) {
            break;
        }
    }
    let said = said.join(" ");
    let lower = said.to_lowercase();
    let notice = [
        "copyright",
        "licen",
        "©",
        "(c)",
        "generated",
        "distribut",
        "created by",
    ];
    let is_code = said.contains(['\\', '{', '}', '#', '$', '=']);
    if said.split_whitespace().count() < 3 || is_code || notice.iter().any(|w| lower.contains(w)) {
        return None;
    }
    let mut letters = said.chars();
    let first = letters.next()?;
    Some(first.to_uppercase().chain(letters).collect())
}

/// How many of a file's first lines its comment is looked for in.
const MOST_HEADER: usize = 40;

/// The architecture of `sources`, the files of a text.
pub(super) fn read(inputs: &Inputs<'_>, sources: &[Source<'_>]) -> Architecture {
    let all = texts(inputs, sources).max(1);
    let mostly = |files: &[Source]| texts(inputs, files) * 100 >= all * MOSTLY;
    let mut pieces: Vec<Piece> = Vec::new();
    let mut dirs = vec![String::new()];
    while let Some(dir) = dirs.pop() {
        let (areas, _) = parts_of_all(&dir, sources);
        let mut own: Vec<Source> = Vec::new();
        for area in areas {
            let inside = sources
                .iter()
                .copied()
                .filter(|(rel, _)| within(rel, &area.rel));
            let inside: Vec<Source> = inside.collect();
            if !area.dir {
                own.extend(inside);
            } else if mostly(&inside) && !folder(&area.name).is_some_and(Kind::is_around) {
                dirs.push(area.rel);
            } else {
                pieces.push(Piece {
                    name: area.name,
                    rel: area.rel,
                    sources: inside,
                    gathers: Vec::new(),
                });
            }
        }
        if own.len() <= MOST_BESIDE || mostly(&own) {
            pieces.extend(own.into_iter().map(Piece::file));
            continue;
        }
        let mut beside = Piece {
            name: base(&dir).to_string(),
            rel: dir,
            sources: own,
            gathers: Vec::new(),
        };
        let document = beside
            .texts(inputs)
            .into_iter()
            .find(|(_, text)| text.document);
        if let Some((document, _)) = document {
            beside.name = base(document).to_string();
        } else if beside.name.is_empty() {
            beside.name = "(root)".to_string();
        }
        pieces.push(beside);
    }
    of(inputs, gathered(inputs, pieces))
}

/// The architecture of `sources`, each a box of its own.
pub(super) fn files(inputs: &Inputs<'_>, sources: &[Source<'_>]) -> Architecture {
    of(inputs, sources.iter().copied().map(Piece::file).collect())
}

/// `pieces`, the chapters of each part of the book as one, where it has
/// several parts of several.
fn gathered<'a>(inputs: &Inputs<'_>, pieces: Vec<Piece<'a>>) -> Vec<Piece<'a>> {
    let mut of_part: HashMap<String, usize> = HashMap::new();
    for part in pieces
        .iter()
        .map(|piece| piece.part(inputs))
        .filter(|part| !part.is_empty())
    {
        *of_part.entry(part.to_string()).or_default() += 1;
    }
    of_part.retain(|_, many| *many > 1);
    if of_part.len() < 2 {
        return pieces;
    }
    let mut out: Vec<Piece> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for piece in pieces {
        let part = piece.part(inputs);
        if !of_part.contains_key(part) {
            out.push(piece);
            continue;
        }
        let part = at.entry(part.to_string()).or_insert_with_key(|part| {
            out.push(Piece {
                name: part.clone(),
                rel: String::new(),
                sources: Vec::new(),
                gathers: Vec::new(),
            });
            out.len() - 1
        });
        out[*part].gathers.push(piece.rel);
        out[*part].sources.extend(piece.sources);
    }
    out
}

/// The architecture whose boxes are `pieces`: the texts as they are read,
/// then what sets them, the most used first — and the rest as one, files no
/// text loads before others.
fn of(inputs: &Inputs<'_>, mut pieces: Vec<Piece>) -> Architecture {
    let used = |piece: &Piece| {
        let by = inputs.imports.iter().filter(|(by, to)| {
            is_read(inputs, by) && piece.sources.iter().any(|(rel, _)| rel == to)
        });
        by.count()
    };
    pieces.sort_by_cached_key(|piece| {
        let (place, used) = (piece.place(inputs), used(piece));
        let idle = place == usize::MAX && used == 0 && piece.is_file();
        (idle, place, std::cmp::Reverse(used), piece.rel.clone())
    });
    let idle =
        |piece: &&Piece| piece.is_file() && piece.place(inputs) == usize::MAX && used(piece) == 0;
    let idle = pieces.iter().rev().take_while(idle).count();
    let all = pieces.len();
    let mut kept = if idle > 1 && idle < all {
        all - idle
    } else {
        all
    };
    if kept > MOST || (kept == MOST && kept < all) {
        kept = MOST - 1;
    }
    let rest = pieces.split_off(kept);
    let mut components: Vec<Component> = pieces
        .into_iter()
        .map(|piece| {
            let texts = piece.texts(inputs);
            let first = texts
                .iter()
                .find(|(_, text)| text.document)
                .or(texts.first());
            let first = first.map(|(rel, _)| *rel);
            Component {
                kind: piece.kind(inputs),
                language: main_language(piece.sources.iter()),
                files: piece.sources.len(),
                about: piece.about(inputs).as_deref().and_then(whole),
                detail: None,
                parts: Vec::new(),
                more_parts: 0,
                entry: first
                    .or(piece.sources.first().map(|(rel, _)| *rel))
                    .map(str::to_string),
                built_on: Vec::new(),
                members: 1,
                name: piece.name,
                rel: piece.rel,
                gathers: piece.gathers,
            }
        })
        .collect();
    settle_abouts(&mut components);
    if !rest.is_empty() {
        let parts = rest.iter().map(|piece| Part {
            name: piece.name.clone(),
            rel: piece.rel.clone(),
            files: piece.sources.len(),
            dir: !piece.is_file(),
            open: piece
                .sources
                .first()
                .map_or(String::new(), |(rel, _)| rel.to_string()),
        });
        components.push(Component {
            name: OTHER.to_string(),
            rel: String::new(),
            kind: None,
            language: None,
            files: rest.iter().map(|piece| piece.sources.len()).sum(),
            about: None,
            detail: None,
            parts: parts.collect(),
            more_parts: 0,
            entry: None,
            built_on: Vec::new(),
            members: 1,
            gathers: Vec::new(),
        });
    }
    Architecture {
        components,
        links: Vec::new(),
        basis: Basis::Folders,
        of_texts: true,
    }
}

/// Each component's role in a text: its documents, its chapters, and what
/// sets them.
pub(super) fn roles(arch: &Architecture) -> Vec<Role> {
    let role = |c: &Component| match c.kind {
        _ if is_other(c) => Role::Other,
        None => Role::Feature,
        Some(Kind::Document) => Role::App,
        Some(Kind::Bibliography) => Role::Data,
        Some(Kind::Macros) => Role::Macros,
        Some(kind) if kind.is_around() => Role::Around,
        Some(_) => Role::Support,
    };
    arch.components.iter().map(role).collect()
}

/// The references between the texts of `arch`, as links beside those it is
/// held together by: `calls` are (the file that refers, the one that is
/// referred to, what it refers to).
pub(super) fn refer(arch: &mut Architecture, files: &[&str], calls: &[(String, String, String)]) {
    let holders: HashMap<&str, usize> = holders(arch, files)
        .into_iter()
        .zip(files)
        .filter_map(|(holder, file)| Some((*file, holder?)))
        .collect();
    let mut linked: HashSet<(usize, usize)> = arch.links.iter().map(|l| (l.from, l.to)).collect();
    for (from, to, _) in calls {
        let (Some(&from), Some(&to)) = (holders.get(from.as_str()), holders.get(to.as_str()))
        else {
            continue;
        };
        let other = is_other(&arch.components[from]) || is_other(&arch.components[to]);
        if from != to && !other && linked.insert((from, to)) {
            arch.links.push(Link {
                from,
                to,
                ..Link::default()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a file is to who reads it: its title, its place and the part of
    /// the book it is in.
    fn chapter(title: &str, place: usize, part: &str) -> Text {
        Text {
            title: Some(title.to_string()),
            place: Some(place),
            part: part.to_string(),
            ..Text::default()
        }
    }

    fn document(title: &str, place: usize) -> Text {
        Text {
            document: true,
            ..chapter(title, place, "")
        }
    }

    /// The architecture of `files`, each with its words, `imports` between
    /// them and what each text among them is.
    fn arch(
        files: &[(&str, &str)],
        imports: &[(&str, &str)],
        texts: &[(&str, Text)],
    ) -> Architecture {
        let words: HashMap<&str, &str> = files.iter().copied().collect();
        let read = |rel: &str| words.get(rel).map(|words| words.to_string());
        super::super::read(&Inputs {
            files: files.iter().map(|(rel, _)| *rel).collect(),
            imports: imports
                .iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect(),
            externals: Vec::new(),
            read: &read,
            summaries: HashMap::new(),
            mains: HashSet::new(),
            texts: texts
                .iter()
                .map(|(rel, text)| (rel.to_string(), text.clone()))
                .collect(),
        })
    }

    fn names(arch: &Architecture) -> Vec<&str> {
        arch.components.iter().map(|c| c.name.as_str()).collect()
    }

    fn named<'a>(arch: &'a Architecture, name: &str) -> &'a Component {
        let found = arch.components.iter().find(|c| c.name == name);
        found.unwrap_or_else(|| panic!("no {name} in {:?}", names(arch)))
    }

    /// A thesis: a document, its chapters in a folder, its style, its works
    /// and its pictures.
    fn thesis() -> Architecture {
        arch(
            &[
                ("main.tex", ""),
                ("refs.bib", ""),
                (
                    "thesis.cls",
                    "\\ProvidesClass{thesis}[2024/05/01 v1.2 Our theses]",
                ),
                ("macros.tex", "% Macros for the proofs\n\\newcommand{\\R}{}"),
                ("chapters/intro.tex", ""),
                ("chapters/results.tex", ""),
                ("chapters/method.tex", ""),
                ("figures/plot.tex", ""),
                ("figures/tree.tex", ""),
                ("scripts/build.py", "print(1)"),
            ],
            &[
                ("main.tex", "thesis.cls"),
                ("main.tex", "macros.tex"),
                ("main.tex", "refs.bib"),
                ("main.tex", "chapters/intro.tex"),
                ("main.tex", "chapters/method.tex"),
                ("main.tex", "chapters/results.tex"),
                ("chapters/results.tex", "figures/plot.tex"),
            ],
            &[
                ("main.tex", document("On Tides", 0)),
                ("chapters/intro.tex", chapter("Introduction", 1, "")),
                ("chapters/method.tex", chapter("Method", 2, "")),
                ("chapters/results.tex", chapter("Results", 3, "")),
                (
                    "macros.tex",
                    Text {
                        commands: true,
                        ..Text::default()
                    },
                ),
            ],
        )
    }

    /// A text's boxes are its chapters as they are read, whatever their
    /// names and folders, then what sets them; each says its own title.
    #[test]
    fn a_text_is_its_chapters_in_the_order_they_are_read() {
        let arch = thesis();
        assert!(arch.of_texts);
        assert_eq!(
            names(&arch)[..4],
            ["main.tex", "intro.tex", "method.tex", "results.tex"]
        );
        let about = |name: &str| named(&arch, name).about.as_deref();
        assert_eq!(about("main.tex"), Some("On Tides"));
        assert_eq!(about("method.tex"), Some("Method"));
        assert_eq!(
            about("thesis.cls"),
            Some("Our theses"),
            "as the class says itself"
        );
        assert_eq!(
            about("macros.tex"),
            Some("Macros for the proofs"),
            "as its comment does"
        );
        let kind = |name: &str| named(&arch, name).kind;
        assert_eq!(kind("main.tex"), Some(Kind::Document));
        assert_eq!(kind("method.tex"), None, "a chapter is what its title says");
        assert_eq!(kind("thesis.cls"), Some(Kind::Styles));
        assert_eq!(kind("macros.tex"), Some(Kind::Macros));
        assert_eq!(kind("refs.bib"), Some(Kind::Bibliography));
        assert_eq!(kind("figures"), Some(Kind::Assets));
        assert_eq!(kind("scripts"), Some(Kind::Tooling));
        let roles = roles(&arch);
        let role = |name: &str| {
            let at = arch.components.iter().position(|c| c.name == name).unwrap();
            roles[at]
        };
        assert_eq!(role("main.tex"), Role::App);
        assert_eq!(role("intro.tex"), Role::Feature);
        assert_eq!(role("refs.bib"), Role::Data);
        assert_eq!(role("scripts"), Role::Around);
    }

    /// A book in parts is its parts, each holding its own chapters; one
    /// with a single part is its chapters.
    #[test]
    fn a_book_in_parts_is_its_parts() {
        let files = ["main.tex", "a.tex", "b.tex", "c.tex", "d.tex", "end.tex"].map(|f| (f, ""));
        let texts = |second: &str| {
            [
                ("main.tex", document("A Book", 0)),
                ("b.tex", chapter("Sets", 1, "Foundations")),
                ("a.tex", chapter("Types", 2, "Foundations")),
                ("d.tex", chapter("Spaces", 3, second)),
                ("c.tex", chapter("Numbers", 4, second)),
                ("end.tex", chapter("Notes", 5, "")),
            ]
        };
        let book = arch(&files, &[], &texts("Mathematics"));
        assert_eq!(
            names(&book),
            ["main.tex", "Foundations", "Mathematics", "end.tex"]
        );
        let part = named(&book, "Foundations");
        assert_eq!(part.gathers, ["a.tex", "b.tex"]);
        assert_eq!(
            (part.files, part.about.as_deref()),
            (2, Some("Sets, Types"))
        );
        assert_eq!(part.entry.as_deref(), Some("b.tex"), "it begins there");
        let book = arch(&files, &[], &texts(""));
        assert_eq!(
            names(&book),
            ["main.tex", "b.tex", "a.tex", "d.tex", "c.tex", "end.tex"]
        );
    }

    /// Code with a paper beside it is code, and so is a package of Typst's,
    /// which documents load; a folder of papers is a text.
    #[test]
    fn code_is_not_read_as_a_text() {
        let paper = || ("paper/main.tex", document("On Tides", 0));
        let code = [
            ("paper/main.tex", ""),
            ("src/a.py", ""),
            ("src/b.py", ""),
            ("src/c.py", ""),
        ];
        assert!(!arch(&code, &[], &[paper()]).of_texts);
        assert!(arch(&code[..2], &[], &[paper()]).of_texts);
        let package = [
            ("typst.toml", ""),
            ("src/lib.typ", ""),
            ("docs/manual.typ", ""),
        ];
        let manual = || ("docs/manual.typ", document("Manual", 0));
        assert!(!arch(&package, &[], &[manual()]).of_texts);
        assert!(arch(&package[1..], &[], &[manual()]).of_texts);
        // Styles alone, with nothing to read in them.
        let styles = [("a.sty", ""), ("b.sty", ""), ("c.sty", ""), ("d.sty", "")];
        assert!(!arch(&styles, &[], &[]).of_texts);
    }

    /// A folder of texts is named by the one that takes in the others: of
    /// two that do, by the one the book takes in; documents that have
    /// nothing to do with each other are each named.
    #[test]
    fn a_folder_is_named_by_the_text_that_takes_in_its_others() {
        let files = [
            "main.tex",
            "a.tex",
            "b.tex",
            "c.tex",
            "sets/all.tex",
            "sets/some.tex",
            "sets/one.tex",
            "sets/two.tex",
        ]
        .map(|f| (f, ""));
        let texts = |all: &[(&'static str, &str)]| {
            let book = [
                ("main.tex", "Logic"),
                ("a.tex", "A"),
                ("b.tex", "B"),
                ("c.tex", "C"),
            ];
            let of = book.iter().chain(all).enumerate();
            of.map(|(i, (rel, title))| {
                let text = match *rel {
                    "main.tex" | "sets/all.tex" | "sets/some.tex" => document(title, i),
                    _ => chapter(title, i, ""),
                };
                (*rel, text)
            })
            .collect::<Vec<_>>()
        };
        let inner = [
            ("sets/all.tex", "Set Theory"),
            ("sets/some.tex", "Sets in Short"),
            ("sets/one.tex", "Unions"),
            ("sets/two.tex", "Orders"),
        ];
        let mut imports = vec![
            ("sets/all.tex", "sets/one.tex"),
            ("sets/all.tex", "sets/two.tex"),
            ("sets/some.tex", "sets/one.tex"),
        ];
        let said = |imports: &[(&str, &str)]| {
            let arch = arch(&files, imports, &texts(&inner));
            named(&arch, "sets").about.clone().unwrap()
        };
        assert_eq!(said(&imports), "Set Theory, Sets in Short, Unions, Orders");
        imports.push(("main.tex", "sets/all.tex"));
        assert_eq!(said(&imports), "Set Theory");
        let one = [
            ("main.tex", "sets/one.tex"),
            ("sets/one.tex", "sets/two.tex"),
        ];
        let chapters = [inner[2], inner[3]];
        let arch = arch(&files, &one, &texts(&chapters));
        assert_eq!(named(&arch, "sets").about.as_deref(), Some("Unions"));
    }

    /// What a file's first comment says of it, and what it does not: its
    /// name, whose it is, for which tool, a line put aside.
    #[test]
    fn a_file_is_said_by_the_comment_it_begins_with() {
        let said = |rel: &str, text: &str| headed(rel, text);
        for (text, expected) in [
            (
                "% macros for the proofs\n\\newcommand",
                "Macros for the proofs",
            ),
            (
                "%% macros.tex\n%%\n%% All of the book's\n%% own commands.\n",
                "All of the book's own commands.",
            ),
            ("% old-name.tex\n% The front matter\n", "The front matter"),
            (
                "%%%%%%%%%%%%\n% Page and margins %\n% and more\n",
                "Page and margins",
            ),
            (
                "% !TEX root = main.tex\n\n% What the notes share\n",
                "What the notes share",
            ),
        ] {
            assert_eq!(
                said("macros.tex", text).as_deref(),
                Some(expected),
                "{text}"
            );
        }
        for text in [
            "",
            "% Macros\n",
            "\\input{a}\n% what is read next is here\n",
            "% Copyright 2024 the authors of it\n",
            "% \\usepackage{amsmath} for the proofs\n",
            "% -*- mode: latex; fill: 80 -*-\n",
        ] {
            assert_eq!(said("macros.tex", text), None, "{text}");
        }
        let typst = "// The look of every page\n#let page() = {}\n";
        assert_eq!(
            said("look.typ", typst).as_deref(),
            Some("The look of every page")
        );
        assert_eq!(
            said("look.typ", "/ The look of it\n"),
            None,
            "a term, not a comment"
        );
        assert_eq!(said("refs.bib", "% The works we cite\n"), None);
    }

    /// What a package says of itself after its date and its version.
    #[test]
    fn a_package_is_said_by_its_own_line() {
        for (text, expected) in [
            (
                "\\ProvidesPackage{norms}[2024/01/01 v1.2 Norms and balls]",
                Some("Norms and balls"),
            ),
            (
                "\\ProvidesClass{thesis}\n  [2024-01-01 Our theses]",
                Some("Our theses"),
            ),
            ("\\ProvidesPackage{norms}[2024/01/01 v1.2]", None),
            ("\\ProvidesPackage{norms}", None),
            (
                "\\ProvidesPackage{norms}[\\filedate\\space Norms and balls]",
                None,
            ),
        ] {
            assert_eq!(provided(text).as_deref(), expected, "{text}");
        }
    }

    /// A chapter that refers to another is joined to it, beside what holds
    /// the text together: once, and never to itself.
    #[test]
    fn references_join_the_chapters() {
        let mut arch = thesis();
        let files = [
            "main.tex",
            "chapters/intro.tex",
            "chapters/method.tex",
            "chapters/results.tex",
        ];
        let cites = |from: usize, to: usize| {
            (
                files[from].to_string(),
                files[to].to_string(),
                "thm:main".to_string(),
            )
        };
        let before = arch.links.len();
        refer(
            &mut arch,
            &files,
            &[cites(3, 2), cites(3, 2), cites(2, 2), cites(0, 1)],
        );
        let added: Vec<(&str, &str)> = arch.links[before..]
            .iter()
            .map(|l| {
                (
                    arch.components[l.from].name.as_str(),
                    arch.components[l.to].name.as_str(),
                )
            })
            .collect();
        assert_eq!(
            added,
            [("results.tex", "method.tex")],
            "main.tex takes in the first"
        );
        assert!(arch.links[before..].iter().all(|l| arch.is_aside(l)));
        assert!(!arch.links[..before].iter().any(|l| arch.is_aside(l)));
    }
}
