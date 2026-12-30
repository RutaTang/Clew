//! A file's icon, by what the file is: where a list names files — the file
//! tree, its filter, Go to File, search results — each says at a glance
//! what kind of file it is, as an editor's tree does.
//!
//! A source file is marked with its language's own logo, in the language's
//! colours, where the icon font has it (Rust's gear, Python's two snakes,
//! TypeScript's square) — a logo the font has not is drawn here (Blood's
//! drop, Rattle's R with its dot); a language with none to draw, and a kind
//! of file that has none,
//! with a short name on a tile of its colour (LN, SQL, CSV…). Files that are not source are drawn with one of Clew's own line
//! glyphs — braces for JSON, a gear for settings, a picture for an image, a
//! lock for a lockfile — and any other file with the plain page it had.
//!
//! The colours are each language's well-known hue, kept readable on the
//! panel in light and dark themes.
//!
//! Every mark fills the same share of its square, centred on what is drawn
//! of it: a logo is cut from the icon font's outlines and sized by the
//! room its ink takes (a wide wordmark as large as a round badge reads), a
//! tile's letters are cut from the code font's and set on their own ink (a
//! line of text sat them a point high on the tile), and each glyph is
//! framed to its own drawing (a lock drawn small in its grid read smaller
//! than a gear drawn large), its stroke kept as wide.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use iced::widget::{container, svg};
use iced::{Color, Element, Length};

use crate::Message;
use crate::glyph::{self, Glyph};
use crate::theme;

/// What a file is drawn as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileMark {
    /// A language's own logo.
    Logo(Logo),
    /// A language's letters on a tile of its colour.
    Tile { letters: &'static str, hue: u32 },
    /// One of Clew's glyphs, in a hue of its own or in the row's plain
    /// colour.
    Glyph { glyph: Glyph, hue: Option<u32> },
}

/// The plain page: a file Clew has no mark for.
const PLAIN: FileMark = FileMark::Glyph {
    glyph: Glyph::File,
    hue: None,
};

/// A language's own logo: a glyph of the icon font, or a shape drawn here
/// where the font has none, each its project's own mark, in the language's
/// colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Logo {
    shape: Shape,
    /// How large it is drawn beside the others, in hundredths: a mark that
    /// is all teeth and holes (Rust's gear) reads smaller than a solid one
    /// of its size (TypeScript's square).
    reads: u8,
    paint: Paint,
    /// What shows through it: the letters cut out of a badge (the white
    /// `TS` of TypeScript's square).
    under: Option<u32>,
}

/// Where a logo's outlines are from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Shape {
    /// A glyph of the icon font, by its place in it.
    Font(char),
    /// Blood's drop, the mark of the language's site and README, which the
    /// icon font has not ([`BLOOD_DROP`]).
    BloodDrop,
    /// Rattle's R with its dot, on its dark tile ([`rattle_mark`]): the
    /// mark of rattlelang.net. The language's own repository has none.
    RattleMark,
}

impl Shape {
    /// Whether the mark stands on a ground of its own: its colours are
    /// read on that, not on the panel, and are kept as they are.
    fn has_ground(self) -> bool {
        self == Shape::RattleMark
    }
}

/// The side of the square [`rattle_mark`] is laid out in, and in it: the
/// tile's corner; the letter's middle, its foot and its height; the dot's
/// middle and its radius. (As the site's own icon has them.)
const RATTLE_BOX: f32 = 64.0;
const RATTLE_CORNER: f32 = 14.0;
const RATTLE_LETTER: (f32, f32, f32) = (29.0, 47.0, 28.0);
const RATTLE_DOT: (f32, f32, f32) = (49.0, 44.0, 5.0);
/// The tile on a light theme and on a dark one (lifted there, where its
/// own near-black is the panel's), the letter, and the dot.
const RATTLE_INKS: Paint = Paint::Split(&[
    (&[0], Ink::Hue(0x17181C, 0x2E3038)),
    (&[1], Ink::Hue(0xF0875A, 0xF0875A)),
    (&[2], Ink::Hue(0x5CC8A8, 0x5CC8A8)),
]);

/// Rattle's mark, three outlines: the tile, the letter and the dot. The R
/// is Inter's (the site sets it in another face, which Clew does not
/// carry), as heavy as Clew has it.
fn rattle_mark() -> Option<LogoCut> {
    let font =
        ab_glyph::FontRef::try_from_slice(crate::fonts::ALL[crate::fonts::UI_BOLD_FACE]).ok()?;
    let curves = curves_of(&font, "R")?;
    let [x0, y0, x1, y1] = ink_of(&curves)?;
    // Everything in the font's units, the letter as it is: one unit of the
    // square is `unit` of them.
    let unit = (y1 - y0) / RATTLE_LETTER.2;
    let (side, r) = (RATTLE_BOX * unit, RATTLE_CORNER * unit);
    let tile = format!(
        "M{r:.1} 0H{a:.1}A{r:.1} {r:.1} 0 0 1 {side:.1} {r:.1}V{a:.1}A{r:.1} {r:.1} 0 0 1 {a:.1} {side:.1}\
         H{r:.1}A{r:.1} {r:.1} 0 0 1 0 {a:.1}V{r:.1}A{r:.1} {r:.1} 0 0 1 {r:.1} 0Z",
        a = side - r,
    );
    let left = RATTLE_LETTER.0 * unit - (x1 - x0) / 2.0;
    let top = RATTLE_LETTER.1 * unit - (y1 - y0);
    let letter = paths_of(&curves, x0 - left, y0 - top).concat();
    let (cx, cy, d) = (
        RATTLE_DOT.0 * unit,
        RATTLE_DOT.1 * unit,
        RATTLE_DOT.2 * unit,
    );
    let dot = format!(
        "M{:.1} {cy:.1}A{d:.1} {d:.1} 0 1 0 {:.1} {cy:.1}A{d:.1} {d:.1} 0 1 0 {:.1} {cy:.1}Z",
        cx - d,
        cx + d,
        cx - d,
    );
    Some(LogoCut {
        outlines: vec![tile, letter, dot],
        width: side,
        height: side,
    })
}

/// Blood's drop, its top left at the origin, y down: a round under a small
/// rounded tip, joined by the two lines that touch both — the outline of
/// the language's own icon (anomalyco/blood, MIT).
const BLOOD_DROP: &str =
    "M140.75 9.88A20 20 0 0 1 175.25 9.88L294.24 212.5A158 158 0 1 1 21.76 212.5Z";
/// How wide and how high [`BLOOD_DROP`] is.
const BLOOD_DROP_BOX: (f32, f32) = (316.0, 450.52);

/// What a logo is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Paint {
    /// All of it in one ink.
    One(Ink),
    /// Some of its outlines, by their place in the glyph, in each ink:
    /// Python's snakes, one blue and one yellow.
    Split(&'static [(&'static [usize], Ink)]),
}

/// A colour of a logo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ink {
    /// On a light theme, and on a dark one.
    Hue(u32, u32),
    /// Kotlin's run of colours, from its top right to its bottom left.
    Kotlin,
}

const fn logo(code: char, reads: u8, paint: Paint, under: Option<u32>) -> FileMark {
    shaped(Shape::Font(code), reads, paint, under)
}

const fn shaped(shape: Shape, reads: u8, paint: Paint, under: Option<u32>) -> FileMark {
    FileMark::Logo(Logo {
        shape,
        reads,
        paint,
        under,
    })
}

/// One hue on every theme.
const fn one(hue: u32) -> Paint {
    Paint::One(Ink::Hue(hue, hue))
}

/// A hue for a light theme and one for a dark.
const fn two(light: u32, dark: u32) -> Paint {
    Paint::One(Ink::Hue(light, dark))
}

/// What shows through a badge whose letters are white.
const WHITE: Option<u32> = Some(0xFFFFFF);

const fn tile(letters: &'static str, hue: u32) -> FileMark {
    FileMark::Tile { letters, hue }
}

const fn mark(glyph: Glyph, hue: Option<u32>) -> FileMark {
    FileMark::Glyph { glyph, hue }
}

/// Settings and build files: a gear, in the row's colour.
const SETTINGS: FileMark = mark(Glyph::Settings, None);
/// Text that is read, not run.
const TEXT: FileMark = mark(Glyph::TextFile, None);

/// The mark of the file named `name` (its last path part).
pub(crate) fn mark_of(name: &str) -> FileMark {
    let lower = name.to_ascii_lowercase();
    // Whole names first: what a file is called can say more than its
    // extension (`Cargo.lock`, `Dockerfile`, `.gitignore`).
    if let Some(mark) = by_name(&lower) {
        return mark;
    }
    match lower.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => by_extension(ext).unwrap_or(PLAIN),
        _ => PLAIN,
    }
}

fn by_name(name: &str) -> Option<FileMark> {
    Some(match name {
        "cargo.lock" | "package-lock.json" | "yarn.lock" | "pnpm-lock.yaml" | "poetry.lock"
        | "gemfile.lock" | "composer.lock" | "go.sum" | "flake.lock" | "uv.lock"
        | "pipfile.lock" | "bun.lockb" | "mix.lock" | "pubspec.lock" | "podfile.lock" => {
            mark(Glyph::Lock, None)
        }
        ".gitignore" | ".gitattributes" | ".gitmodules" | ".gitkeep" | ".mailmap" => {
            mark(Glyph::Branch, Some(0xF05032))
        }
        "dockerfile"
        | "containerfile"
        | ".dockerignore"
        | "docker-compose.yml"
        | "docker-compose.yaml"
        | "compose.yml"
        | "compose.yaml" => mark(Glyph::Cube, Some(0x2496ED)),
        "makefile" | "gnumakefile" | "justfile" | "cmakelists.txt" | "meson.build"
        | "build.gradle" | "build.gradle.kts" | "settings.gradle" | "rakefile" | "gemfile"
        | "pipfile" | "procfile" | "vagrantfile" | ".editorconfig" | ".env" => SETTINGS,
        _ if name.starts_with(".env.") => SETTINGS,
        _ if name.starts_with("readme") => mark(Glyph::OpenBook, Some(0x3B82C4)),
        _ if name.starts_with("license")
            || name.starts_with("licence")
            || name.starts_with("copying")
            || name.starts_with("notice") =>
        {
            TEXT
        }
        _ if name.starts_with("dockerfile.") || name.ends_with(".dockerfile") => {
            mark(Glyph::Cube, Some(0x2496ED))
        }
        _ if name.ends_with(".lock") => mark(Glyph::Lock, None),
        _ => return None,
    })
}

fn by_extension(ext: &str) -> Option<FileMark> {
    Some(match ext {
        // Languages Clew reads, then others often met in a project: each
        // by its own logo where the icon font has one, and where that reads
        // at this size (Lean's is a word, Objective-C's a line of small
        // letters in a ring; a header is no language).
        "rs" => logo('\u{e7a8}', 106, one(0xD2632A), None),
        "py" | "pyi" | "pyw" | "pyx" => logo(
            '\u{e73c}',
            100,
            Paint::Split(&[
                (&[0, 1], Ink::Hue(0x3776AB, 0x4B8BC8)),
                (&[2, 3], Ink::Hue(0xF2BF27, 0xFFD43B)),
            ]),
            None,
        ),
        "ipynb" => logo('\u{e80f}', 100, one(0xF37626), None),
        "ts" | "mts" | "cts" | "tsx" => logo('\u{e8ca}', 94, one(0x3178C6), WHITE),
        "js" | "mjs" | "cjs" | "jsx" => logo('\u{e781}', 94, one(0xF7DF1E), Some(0x1D1D1F)),
        "go" => logo('\u{f07d3}', 100, one(0x00ADD8), None),
        "c" => logo('\u{e771}', 102, one(0x5C8DBC), WHITE),
        "h" => tile("H", 0x5C8DBC),
        "cpp" | "cc" | "cxx" | "c++" | "ipp" | "tpp" => {
            logo('\u{e7a3}', 102, two(0x00599C, 0x1A6FB3), WHITE)
        }
        "hpp" | "hh" | "hxx" | "h++" => tile("H", 0x1A6FB3),
        "java" => logo(
            '\u{e738}',
            106,
            Paint::Split(&[
                (&[2, 6], Ink::Hue(0xE76F00, 0xF58219)),
                (&[0, 1, 3, 4, 5, 7], Ink::Hue(0x4C7A9B, 0x79A8C9)),
            ]),
            None,
        ),
        "kt" | "kts" => logo('\u{e81b}', 90, Paint::One(Ink::Kotlin), None),
        "scala" | "sc" => logo('\u{e737}', 90, two(0xDC322F, 0xE5504D), None),
        // (Groovy's star is a word across a star: a smudge at this size.)
        "groovy" | "gradle" => tile("GR", 0x4298B8),
        "cs" => logo('\u{e7b2}', 102, two(0x813084, 0x9A4B9D), WHITE),
        "fs" | "fsx" | "fsi" => logo('\u{e7a7}', 100, one(0x378BBA), None),
        "php" => logo('\u{e73d}', 106, one(0x777BB4), WHITE),
        "rb" | "erb" | "rake" | "gemspec" => logo('\u{e739}', 100, two(0xCC342D, 0xE0514A), None),
        "swift" => logo('\u{e755}', 100, one(0xF05138), WHITE),
        "m" | "mm" => tile("OC", 0x438EFF),
        "zig" | "zon" => logo('\u{e8ef}', 100, one(0xF7A41D), None),
        "dfy" => tile("DF", 0xD9A520),
        "blood" => shaped(Shape::BloodDrop, 96, one(0xDC1F3A), None),
        "rt" => shaped(Shape::RattleMark, 94, RATTLE_INKS, None),
        // (Rattle's proof language has no mark.)
        "antt" => tile("AN", 0x5F7FD6),
        "sol" => logo('\u{e8a6}', 100, one(0x62A0B0), None),
        "lean" => tile("LN", 0x4E70B8),
        "tex" | "ltx" | "latex" | "sty" | "cls" | "clo" | "dtx" | "ins" | "tikz" => {
            logo('\u{e8be}', 100, one(0x5F8A1E), None)
        }
        "bib" | "bst" | "bbl" | "bbx" | "cbx" | "lbx" => tile("BIB", 0xA07B45),
        "typ" => logo('\u{f37f}', 92, two(0x239DAD, 0x35B2C2), None),
        "hs" | "lhs" | "cabal" => logo(
            '\u{e777}',
            100,
            Paint::Split(&[
                (&[0], Ink::Hue(0x453A62, 0x8375B3)),
                (&[1], Ink::Hue(0x5E5086, 0xA292D4)),
                (&[2, 3], Ink::Hue(0x8F4E8B, 0xC57FC0)),
            ]),
            None,
        ),
        "erl" | "hrl" => logo('\u{e7b1}', 96, two(0xA90533, 0xD63A64), None),
        "ex" | "exs" | "heex" => logo('\u{e62d}', 96, two(0x6E4A7E, 0xA87CBD), None),
        "sql" => tile("SQL", 0xE38C00),
        "lua" | "rockspec" => logo('\u{e826}', 100, two(0x000080, 0x6F86E8), None),
        "dart" => logo(
            '\u{e798}',
            100,
            Paint::Split(&[
                (&[0, 1], Ink::Hue(0x13B9FD, 0x13B9FD)),
                (&[2, 3, 4, 5], Ink::Hue(0x0175C2, 0x2A94DD)),
            ]),
            None,
        ),
        "r" => logo('\u{e68a}', 100, one(0x198CE7), None),
        "jl" => logo(
            '\u{e80d}',
            96,
            Paint::Split(&[
                (&[0], Ink::Hue(0xCB3C33, 0xD5635C)),
                (&[1], Ink::Hue(0x9558B2, 0xAA79C1)),
                (&[2], Ink::Hue(0x389826, 0x60AD51)),
            ]),
            None,
        ),
        "ml" | "mli" => logo('\u{e84e}', 96, one(0xEF7A08), None),
        "clj" | "cljs" | "cljc" | "edn" => logo('\u{e768}', 100, one(0x5881D8), None),
        "elm" => logo('\u{e7ce}', 94, one(0x60B5CC), None),
        "nim" => logo('\u{e841}', 100, one(0xFFC200), None),
        "v" | "sv" | "vhd" | "vhdl" => tile("HD", 0x848BF3),
        "pl" | "pm" => logo('\u{e769}', 100, one(0x0298C3), None),
        "vue" => logo(
            '\u{e8dc}',
            100,
            Paint::Split(&[
                (&[0], Ink::Hue(0x41B883, 0x41B883)),
                (&[1], Ink::Hue(0x35495E, 0x7A93AB)),
            ]),
            None,
        ),
        "svelte" => logo('\u{e8b7}', 100, one(0xFF3E00), None),
        "astro" => logo('\u{e735}', 100, one(0xFF5A03), None),
        "sh" | "bash" | "zsh" | "fish" | "ksh" => tile("SH", 0x4EAA25),
        "ps1" | "psm1" | "psd1" => logo('\u{e86c}', 100, two(0x2B5797, 0x5391FE), WHITE),
        "bat" | "cmd" => tile("BAT", 0xC1F12E),
        "html" | "htm" | "xhtml" => logo('\u{e736}', 100, one(0xE34C26), WHITE),
        "xml" | "xsd" | "xsl" | "xslt" | "plist" | "csproj" | "fsproj" | "vcxproj" => {
            tile("<>", 0x0060AC)
        }
        "css" => logo('\u{e749}', 100, one(0x2965F1), WHITE),
        "scss" | "sass" => logo('\u{e74b}', 100, one(0xC6538C), None),
        "less" => logo('\u{e758}', 100, two(0x1D365D, 0x6F8FC0), None),
        "md" | "markdown" | "mdx" | "mdown" => logo('\u{e73e}', 100, one(0x519ABA), None),
        "rst" | "adoc" | "asciidoc" | "org" => TEXT,
        "txt" | "log" | "text" => TEXT,
        "json" | "jsonc" | "json5" | "jsonl" | "ndjson" | "geojson" => {
            mark(Glyph::Braces, Some(0xCBA200))
        }
        "toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" | "config" | "properties" | "env"
        | "editorconfig" | "sln" | "mk" | "cmake" | "nix" | "tf" | "hcl" => SETTINGS,
        "lock" => mark(Glyph::Lock, None),
        "proto" => tile("PB", 0x4285F4),
        "graphql" | "gql" => logo('\u{e7f4}', 100, one(0xE10098), None),
        "wasm" | "wat" => logo('\u{e8e0}', 94, one(0x654FF0), WHITE),
        "csv" | "tsv" => tile("CSV", 0x2E8B57),
        "xlsx" | "xlsm" | "xls" => tile("XL", 0x1D6F42),
        "parquet" => tile("PQ", 0x3F7CAC),
        "db" | "db3" | "sqlite" | "sqlite3" | "s3db" | "sl3" => {
            mark(Glyph::Database, Some(0x3F7CAC))
        }
        "zip" | "jar" | "war" | "whl" | "apk" | "ipa" | "vsix" | "nupkg" | "tar" | "tgz"
        | "tbz" | "tbz2" | "txz" | "tzst" | "gz" | "bz2" | "xz" | "zst" => {
            mark(Glyph::Archive, None)
        }
        "onnx" | "safetensors" | "gguf" | "pt" | "pth" | "ckpt" => tile("AI", 0x7A5AF8),
        "npy" | "npz" => tile("NP", 0x4D77CF),
        "mmd" | "mermaid" => mark(Glyph::Diagram, Some(0xE0407A)),
        "pdf" => tile("PDF", 0xE5252A),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "icns" | "tif" | "tiff"
        | "avif" | "heic" | "svg" => mark(Glyph::Image, Some(0x9A6FD6)),
        _ => return None,
    })
}

/// The colour `0xRRGGBB` is.
fn rgb(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// `hue`, made readable on `back`: drawn toward the text colour until it
/// stands out as a small mark must — a pale yellow on a light theme
/// darkened, a deep navy on a dark one lightened.
fn readable_on(hue: Color, back: Color) -> Color {
    standing_out(hue, back, MIN_CONTRAST)
}

/// `hue`, drawn toward the text colour until it stands `contrast` from
/// `back`.
fn standing_out(hue: Color, back: Color, contrast: f32) -> Color {
    let toward = theme::fg();
    let mut t = 0.0;
    let mut ink = hue;
    while theme::contrast(ink, back) < contrast && t < 1.0 {
        t += 0.1;
        ink = theme::mix(hue, toward, t);
    }
    ink
}

/// `hue`, made readable on the panel.
pub(crate) fn readable(hue: Color) -> Color {
    readable_on(hue, theme::bg_panel())
}

/// How far a mark's colour stands from what is under it: between WCAG's for
/// graphics (3) and for small text (4.5) — a tile's letters are both.
const MIN_CONTRAST: f32 = 4.0;

/// How far a logo's colour stands from the panel at the least: a solid
/// shape in a colour of its own is told by its hue as much as by how dark
/// it is, and is known by that colour — Python's yellow, drawn toward the
/// text's until it stood as letters must, was olive on a light theme. Under
/// this, a colour is all but the panel's (a navy on a dark one).
const LOGO_CONTRAST: f32 = 1.5;

/// The share of the icon's square a tile fills.
const TILE_SHARE: f32 = 6.0 / 7.0;

/// The share a glyph's drawing fills at its longest, stroke and all: less
/// than a tile's, as a dark outline out to its edge reads larger than a
/// pale tile of the same size.
const GLYPH_SHARE: f32 = 0.74;

/// The side of the square a logo reads as large as, as a share of the
/// icon's: its ink's width and height taken together, so a wide wordmark
/// and a round badge take as much room. Held to the icon's own square the
/// long way.
const LOGO_SHARE: f32 = 0.8;

/// How much smaller than a badge what shows through it is drawn: inside
/// its edge, which would else show a rim of it.
const UNDER_SHARE: f32 = 0.96;

/// The icon of the file named `name`, `size` square; `plain` colours a
/// mark with no hue of its own (as the row's other icons are).
pub(crate) fn file_icon<'a>(name: &str, size: f32, plain: Color) -> Element<'a, Message> {
    let body: Element<'a, Message> = match mark_of(name) {
        FileMark::Glyph { glyph, hue } => {
            framed(glyph, hue.map_or(plain, |h| readable(rgb(h))), size)
        }
        FileMark::Tile { letters, hue } => {
            tile_icon(letters, hue, size).unwrap_or_else(|| framed(Glyph::File, plain, size))
        }
        FileMark::Logo(logo) => {
            logo_icon(logo, size, None).unwrap_or_else(|| framed(Glyph::File, plain, size))
        }
    };
    container(body).center(Length::Fixed(size)).into()
}

/// [`file_icon`] in one ink, whatever the file's kind — its mark's shape
/// without its colour, a lettered tile as the plain file: for a row drawn
/// faint (a file the project leaves out, in the Files view), where a kind's
/// own colour was the brightest thing on it.
pub(crate) fn file_icon_in<'a>(name: &str, size: f32, ink: Color) -> Element<'a, Message> {
    let body = match mark_of(name) {
        FileMark::Glyph { glyph, .. } => framed(glyph, ink, size),
        FileMark::Tile { .. } => framed(Glyph::File, ink, size),
        FileMark::Logo(logo) => {
            logo_icon(logo, size, Some(ink)).unwrap_or_else(|| framed(Glyph::File, ink, size))
        }
    };
    container(body).center(Length::Fixed(size)).into()
}

/// The colour a logo's `ink` is on this theme. `badge`: one whose letters
/// show another colour through it stands out by those, and keeps its own
/// (JavaScript's yellow, on a light panel).
fn logo_ink(ink: Ink, badge: bool) -> Option<Color> {
    let Ink::Hue(light, dark) = ink else {
        return None;
    };
    let hue = rgb(if theme::is_light() { light } else { dark });
    Some(match badge {
        true => hue,
        false => standing_out(hue, theme::bg_panel(), LOGO_CONTRAST),
    })
}

/// A language's `logo`, `size` square, in its colours — or, `flat`, all of
/// it in that one ink. `None` if the icon font has no such glyph.
fn logo_icon<'a>(logo: Logo, size: f32, flat: Option<Color>) -> Option<Element<'a, Message>> {
    let cut = logo_cut(logo.shape)?;
    let reads = size * LOGO_SHARE * f32::from(logo.reads) / 100.0;
    let scale = (reads / (cut.width * cut.height).sqrt()).min(size / cut.width.max(cut.height));
    let (x, y) = (
        (size - cut.width * scale) / 2.0,
        (size - cut.height * scale) / 2.0,
    );
    let place = format!("translate({x:.3} {y:.3}) scale({scale:.6})");
    let mut body = String::new();
    let badge = logo.under.filter(|_| flat.is_none());
    // A mark on its own ground keeps its colours as a badge does; in one
    // ink, what stands on the ground is cut out of it.
    let own_colours = badge.is_some() || logo.shape.has_ground();
    let rule = match logo.shape.has_ground() && flat.is_some() {
        true => " fill-rule='evenodd'",
        false => "",
    };
    if let (Some(under), Some(first)) = (badge, cut.outlines.first()) {
        let mid = size / 2.0;
        body.push_str(&format!(
            "<path transform='translate({mid} {mid}) scale({UNDER_SHARE}) translate(-{mid} -{mid}) {place}' \
             d='{first}' fill='{}'/>",
            hex(rgb(under)),
        ));
    }
    let all: Vec<usize> = (0..cut.outlines.len()).collect();
    let parts: Vec<(&[usize], Ink)> = match &logo.paint {
        Paint::One(ink) => vec![(&all, *ink)],
        Paint::Split(parts) => parts.to_vec(),
    };
    let mut runs = false;
    // One ink, one path: an outline inside another of its ink is a hole
    // in it, as the font draws it.
    let mut draw = |which: &[usize], fill: String| {
        let d: String = which
            .iter()
            .filter_map(|&at| cut.outlines.get(at))
            .map(String::as_str)
            .collect();
        body.push_str(&format!(
            "<path transform='{place}' d='{d}' fill='{fill}'{rule}/>"
        ));
    };
    match flat {
        Some(ink) => draw(&all, hex(ink)),
        None => {
            for (which, ink) in parts {
                let fill = match logo_ink(ink, own_colours) {
                    Some(colour) => hex(colour),
                    None => {
                        runs = true;
                        "url(#k)".to_string()
                    }
                };
                draw(which, fill);
            }
        }
    }
    let run = match runs {
        true => {
            "<linearGradient id='k' x1='1' y1='0' x2='0' y2='1'>\
             <stop offset='0' stop-color='#e44857'/><stop offset='.47' stop-color='#c711e1'/>\
             <stop offset='1' stop-color='#7f52ff'/></linearGradient>"
        }
        false => "",
    };
    let doc = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {size} {size}'>{run}{body}</svg>"
    );
    Some(
        svg(svg::Handle::from_memory(doc.into_bytes()))
            .width(size)
            .height(size)
            .into(),
    )
}

/// A logo's outlines, in the icon font's units or its own: each its own
/// path, set with the whole ink's top left at the origin, y down.
struct LogoCut {
    outlines: Vec<String>,
    width: f32,
    height: f32,
}

/// The outlines of `shape`: a glyph of the icon font, cut once, or the
/// shape drawn here.
fn logo_cut(shape: Shape) -> Option<Arc<LogoCut>> {
    static CUTS: OnceLock<Mutex<HashMap<Shape, Option<Arc<LogoCut>>>>> = OnceLock::new();
    let cuts = CUTS.get_or_init(Default::default);
    let mut cuts = cuts.lock().unwrap_or_else(|e| e.into_inner());
    cuts.entry(shape)
        .or_insert_with(|| {
            let code = match shape {
                Shape::Font(code) => code,
                Shape::BloodDrop => {
                    return Some(Arc::new(LogoCut {
                        outlines: vec![BLOOD_DROP.to_string()],
                        width: BLOOD_DROP_BOX.0,
                        height: BLOOD_DROP_BOX.1,
                    }));
                }
                Shape::RattleMark => return rattle_mark().map(Arc::new),
            };
            let font = ab_glyph::FontRef::try_from_slice(crate::icons::FONT_BYTES).ok()?;
            let curves = curves_of(&font, &code.to_string())?;
            let [x0, y0, x1, y1] = ink_of(&curves)?;
            Some(Arc::new(LogoCut {
                outlines: paths_of(&curves, x0, y0),
                width: x1 - x0,
                height: y1 - y0,
            }))
        })
        .clone()
}

/// `glyph` framed to its own drawing, filling [`GLYPH_SHARE`] of `size`.
fn framed<'a>(glyph: Glyph, color: Color, size: f32) -> Element<'a, Message> {
    let [x0, y0, x1, y1] = drawn(glyph);
    // The drawing's longest side, with the stroke round it, fills the
    // share: the frame is the drawing's centre, out to where that falls.
    let geometry = GLYPH_SHARE - glyph::STROKE / 24.0;
    let side = (x1 - x0).max(y1 - y0) / geometry;
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    glyph::icon_framed(glyph, color, size, [cx - side / 2.0, cy - side / 2.0, side])
}

/// Where a mark's glyph is drawn in its 24-unit grid — left, top, right,
/// bottom of its lines, without their stroke.
fn drawn(glyph: Glyph) -> [f32; 4] {
    match glyph {
        Glyph::Lock => [5.0, 4.5, 19.0, 20.0],
        Glyph::Branch => [2.75, 2.5, 21.25, 21.5],
        Glyph::Settings => [2.95, 2.0, 21.05, 22.0],
        Glyph::Braces => [3.0, 3.0, 21.0, 21.0],
        Glyph::Cube => [4.5, 3.8, 19.5, 20.2],
        Glyph::OpenBook => [2.0, 3.0, 22.0, 21.0],
        Glyph::Image => [3.0, 4.0, 21.0, 20.0],
        Glyph::File | Glyph::TextFile => [4.0, 2.0, 20.0, 22.0],
        Glyph::Database => [4.5, 3.0, 19.5, 21.0],
        Glyph::Archive => [2.75, 4.0, 21.25, 20.0],
        Glyph::Diagram => [2.75, 3.5, 21.25, 20.5],
        _ => [0.0, 0.0, 24.0, 24.0],
    }
}

/// A language's `letters` on a tile of its colour, `size` square: the
/// letters' outlines set on the middle of their own ink. `None` if the
/// code font has none to give.
fn tile_icon<'a>(letters: &'static str, hue: u32, size: f32) -> Option<Element<'a, Message>> {
    let cut = outlines(letters)?;
    let alpha = if theme::is_light() { 0.14 } else { 0.24 };
    // Read on the tile, the wash over the panel, not on the panel.
    let ink = readable_on(rgb(hue), theme::mix(theme::bg_panel(), rgb(hue), alpha));
    // Whole pixels, for edges as sharp as the glyphs' beside it.
    let side = (size * TILE_SHARE).round();
    // Fewer letters, larger: one fills the tile as two do; none wider
    // than the tile leaves room for.
    let em = side
        * match letters.chars().count() {
            1 => 0.72,
            2 => 0.6,
            _ => 0.48,
        };
    let scale = (em / cut.em).min(side * 0.8 / cut.width);
    let (x, y) = (
        (side - cut.width * scale) / 2.0,
        (side - cut.height * scale) / 2.0,
    );
    // The letters alone in the image, opaque; the tile is the box's own
    // fill, which blends with whatever row it is on (the image's renderer
    // greys a translucent fill).
    let doc = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {side} {side}'>\
         <path transform='translate({x} {y}) scale({scale})' d='{d}' fill='{ink}'/></svg>",
        d = cut.path,
        ink = hex(ink),
    );
    let wash = Color {
        a: alpha,
        ..rgb(hue)
    };
    Some(
        container(
            svg(svg::Handle::from_memory(doc.into_bytes()))
                .width(side)
                .height(side),
        )
        .width(side)
        .height(side)
        .style(move |_| container::Style {
            background: Some(wash.into()),
            border: iced::Border {
                radius: (side * 0.22).into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into(),
    )
}

/// A label's letters as one outline, in the code font's units: its path
/// set with its ink's top left at the origin, y down.
struct Cut {
    path: String,
    width: f32,
    height: f32,
    /// The font's em, in the same units.
    em: f32,
}

/// Each label's cut, or that the font had none to give.
type Cuts = Mutex<HashMap<&'static str, Option<Arc<Cut>>>>;

/// `letters` cut from JetBrains Mono Bold, once per label.
fn outlines(letters: &'static str) -> Option<Arc<Cut>> {
    static CUTS: OnceLock<Cuts> = OnceLock::new();
    let cuts = CUTS.get_or_init(Default::default);
    let mut cuts = cuts.lock().unwrap_or_else(|e| e.into_inner());
    cuts.entry(letters)
        .or_insert_with(|| cut(letters).map(Arc::new))
        .clone()
}

fn cut(letters: &str) -> Option<Cut> {
    use ab_glyph::Font as _;
    let font =
        ab_glyph::FontRef::try_from_slice(crate::fonts::ALL[crate::fonts::CODE_BOLD_FACE]).ok()?;
    let curves = curves_of(&font, letters)?;
    let [x0, y0, x1, y1] = ink_of(&curves)?;
    Some(Cut {
        path: paths_of(&curves, x0, y0).concat(),
        width: x1 - x0,
        height: y1 - y0,
        em: font.units_per_em().unwrap_or(1000.0),
    })
}

/// Each segment of every one of `letters` in `font`, set along the line,
/// y down. `None` where the font has not one of them.
fn curves_of(font: &ab_glyph::FontRef, letters: &str) -> Option<Vec<Vec<ab_glyph::Point>>> {
    use ab_glyph::{Font as _, OutlineCurve, Point};
    let mut curves: Vec<Vec<Point>> = Vec::new();
    let mut pen = 0.0;
    for ch in letters.chars() {
        let id = font.glyph_id(ch);
        if id.0 == 0 {
            return None;
        }
        if let Some(outline) = font.outline(id) {
            let at = |p: Point| Point {
                x: p.x + pen,
                y: -p.y,
            };
            for curve in outline.curves {
                curves.push(match curve {
                    OutlineCurve::Line(a, b) => vec![at(a), at(b)],
                    OutlineCurve::Quad(a, b, c) => vec![at(a), at(b), at(c)],
                    OutlineCurve::Cubic(a, b, c, d) => vec![at(a), at(b), at(c), at(d)],
                });
            }
        }
        pen += font.h_advance_unscaled(id);
    }
    Some(curves)
}

/// The bounds of the ink `curves` draw — left, top, right, bottom: each
/// curve walked, not its control points, which stand off a round letter's
/// edge. `None` where they draw nothing.
fn ink_of(curves: &[Vec<ab_glyph::Point>]) -> Option<[f32; 4]> {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for c in curves {
        for step in 0..=16 {
            let p = point_on(c, step as f32 / 16.0);
            (x0, y0, x1, y1) = (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y));
        }
    }
    (!curves.is_empty() && x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

/// `curves` as paths, one for each outline they close (a segment that
/// begins where the last did not end begins the next), with (`x0`, `y0`)
/// at the origin.
fn paths_of(curves: &[Vec<ab_glyph::Point>], x0: f32, y0: f32) -> Vec<String> {
    use ab_glyph::Point;
    let mut paths: Vec<String> = Vec::new();
    let mut last: Option<Point> = None;
    let f = |p: &Point| format!("{:.1} {:.1}", p.x - x0, p.y - y0);
    for c in curves {
        if last.is_none_or(|l| (l.x - c[0].x).abs() > 0.01 || (l.y - c[0].y).abs() > 0.01) {
            if let Some(path) = paths.last_mut() {
                path.push('Z');
            }
            paths.push(format!("M{}", f(&c[0])));
        }
        let Some(path) = paths.last_mut() else {
            continue;
        };
        match c.len() {
            2 => path.push_str(&format!("L{}", f(&c[1]))),
            3 => path.push_str(&format!("Q{} {}", f(&c[1]), f(&c[2]))),
            _ => path.push_str(&format!("C{} {} {}", f(&c[1]), f(&c[2]), f(&c[3]))),
        }
        last = c.last().copied();
    }
    if let Some(path) = paths.last_mut() {
        path.push('Z');
    }
    paths
}

/// The point at `t` along a line or Bézier curve through `c`.
fn point_on(c: &[ab_glyph::Point], t: f32) -> ab_glyph::Point {
    let mut ps = c.to_vec();
    while ps.len() > 1 {
        ps = ps
            .windows(2)
            .map(|w| ab_glyph::Point {
                x: w[0].x + (w[1].x - w[0].x) * t,
                y: w[0].y + (w[1].y - w[0].y) * t,
            })
            .collect();
    }
    ps[0]
}

/// `#rrggbb` of `c`.
fn hex(c: Color) -> String {
    let [r, g, b, _] = c.into_rgba8();
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each file is marked by what it is: its language's logo, or its
    /// letters where the icon font has no logo of it, a glyph for what is
    /// not source, its whole name before its extension, and the plain page
    /// for anything else.
    #[test]
    fn files_are_marked_by_what_they_are() {
        let letters = |name: &str| match mark_of(name) {
            FileMark::Tile { letters, .. } => Some(letters),
            FileMark::Glyph { .. } | FileMark::Logo(_) => None,
        };
        let glyph = |name: &str| match mark_of(name) {
            FileMark::Glyph { glyph, .. } => Some(glyph),
            FileMark::Tile { .. } | FileMark::Logo(_) => None,
        };
        let shape = |name: &str| match mark_of(name) {
            FileMark::Logo(logo) => Some(logo.shape),
            FileMark::Tile { .. } | FileMark::Glyph { .. } => None,
        };
        let logo = |name: &str| match shape(name) {
            Some(Shape::Font(code)) => Some(code),
            _ => None,
        };
        assert_eq!(logo("lib.rs"), Some('\u{e7a8}'));
        assert_eq!(logo("main.py"), Some('\u{e73c}'));
        assert_eq!(logo("App.TSX"), Some('\u{e8ca}'), "any case");
        assert_eq!(logo("index.mjs"), Some('\u{e781}'));
        assert_eq!(logo("server.go"), Some('\u{f07d3}'));
        assert_eq!(logo("engine.cpp"), Some('\u{e7a3}'));
        assert_eq!(logo("guide.md"), Some('\u{e73e}'));
        // A logo the font has not is drawn here: no letters for it.
        assert_eq!(shape("cart.blood"), Some(Shape::BloodDrop));
        assert_eq!(letters("cart.blood"), None);
        assert_eq!(shape("cart.rt"), Some(Shape::RattleMark));
        assert_eq!(letters("cart.rt"), None);
        // Its proof language has none to draw.
        assert_eq!(letters("Totals.antt"), Some("AN"));
        // A header is no language, and these have no logo in the font.
        assert_eq!(letters("engine.h"), Some("H"));
        assert_eq!(letters("Proof.lean"), Some("LN"));
        assert_eq!(letters("schema.sql"), Some("SQL"));
        assert_eq!(letters("README.md"), None, "README is a book first");
        assert_eq!(logo("README.md"), None);
        assert_eq!(glyph("README.md"), Some(Glyph::OpenBook));
        assert_eq!(glyph("Cargo.lock"), Some(Glyph::Lock));
        assert_eq!(glyph("yarn.lock"), Some(Glyph::Lock));
        assert_eq!(
            glyph("package-lock.json"),
            Some(Glyph::Lock),
            "a lockfile, not JSON"
        );
        assert_eq!(glyph("package.json"), Some(Glyph::Braces));
        assert_eq!(glyph(".gitignore"), Some(Glyph::Branch));
        assert_eq!(glyph("Dockerfile"), Some(Glyph::Cube));
        assert_eq!(glyph("Cargo.toml"), Some(Glyph::Settings));
        assert_eq!(glyph("Makefile"), Some(Glyph::Settings));
        assert_eq!(glyph(".env.local"), Some(Glyph::Settings));
        assert_eq!(glyph("logo.PNG"), Some(Glyph::Image));
        assert_eq!(glyph("LICENSE"), Some(Glyph::TextFile));
        assert_eq!(glyph("notes.txt"), Some(Glyph::TextFile));
        assert_eq!(glyph("shop.sqlite3"), Some(Glyph::Database));
        assert_eq!(glyph("site.tar.gz"), Some(Glyph::Archive));
        assert_eq!(glyph("flow.mmd"), Some(Glyph::Diagram));
        assert_eq!(letters("net.onnx"), Some("AI"));
        // Nothing known: the plain page — a dotfile's dot is not an
        // extension, nor is an unknown one.
        assert_eq!(mark_of("data.xyz"), PLAIN);
        assert_eq!(mark_of(".bashrc"), PLAIN);
        assert_eq!(mark_of("rs"), PLAIN);
    }

    /// Every mark is drawn to its frame: each logo cut from the icon
    /// font, with every outline its colours name, each tile's letters cut
    /// from the code font, to fit the tile, and each glyph framed to its
    /// drawing.
    #[test]
    fn every_mark_is_drawn_to_its_frame() {
        let exts = [
            "rs", "py", "ipynb", "ts", "js", "go", "c", "h", "cpp", "hpp", "java", "kt", "scala",
            "groovy", "cs", "fs", "php", "rb", "swift", "m", "zig", "dfy", "blood", "rt", "antt",
            "sol", "lean", "hs", "cabal", "erl", "ex", "sql", "lua", "rockspec", "dart", "r", "jl",
            "ml", "clj", "elm", "nim", "v", "pl", "vue", "svelte", "astro", "sh", "ps1", "bat",
            "html", "xml", "css", "scss", "less", "md", "rst", "txt", "json", "toml", "lock",
            "proto", "graphql", "wasm", "csv", "xlsx", "parquet", "pdf", "png", "tex", "sty",
            "bib", "typ",
        ];
        let names = [".gitignore", "Dockerfile", "README", "Makefile", "data.xyz"];
        let all = exts
            .iter()
            .map(|e| format!("a.{e}"))
            .chain(names.iter().map(|n| n.to_string()));
        let mut logos = 0;
        for name in all {
            match mark_of(&name) {
                FileMark::Logo(logo) => {
                    logos += 1;
                    let cut = logo_cut(logo.shape).unwrap_or_else(|| panic!("{name}: no logo cut"));
                    assert!(cut.width > 0.0 && cut.height > 0.0, "{name}");
                    for outline in &cut.outlines {
                        assert!(outline.starts_with('M') && outline.ends_with('Z'), "{name}");
                    }
                    if let Paint::Split(parts) = logo.paint {
                        let mut named: Vec<usize> = parts
                            .iter()
                            .flat_map(|(which, _)| which.iter().copied())
                            .collect();
                        named.sort_unstable();
                        let all: Vec<usize> = (0..cut.outlines.len()).collect();
                        assert_eq!(named, all, "{name}: each outline in one colour");
                    }
                }
                FileMark::Tile { letters, .. } => {
                    let cut = outlines(letters).unwrap_or_else(|| panic!("{name}: {letters} cut"));
                    assert!(cut.width > 0.0 && cut.height > 0.0, "{name}");
                    assert!(
                        cut.path.starts_with('M') && cut.path.ends_with('Z'),
                        "{name}"
                    );
                }
                FileMark::Glyph { glyph, .. } => {
                    assert_ne!(
                        drawn(glyph),
                        [0.0, 0.0, 24.0, 24.0],
                        "{name}: {glyph:?} framed"
                    );
                }
            }
        }
        assert!(logos > 40, "{logos} languages by their logo");
    }

    /// A tile's letters stand out from the tile under them, and a glyph's
    /// hue from the panel, in a light theme and a dark one.
    #[test]
    fn marks_are_readable_in_light_and_dark() {
        let names = [
            "a.rs",
            "a.py",
            "a.ts",
            "a.js",
            "a.go",
            "a.c",
            "a.h",
            "a.cpp",
            "a.java",
            "a.kt",
            "a.cs",
            "a.php",
            "a.rb",
            "a.swift",
            "a.zig",
            "a.blood",
            "a.lean",
            "a.hs",
            "a.erl",
            "a.sql",
            "a.lua",
            "a.dart",
            "a.sh",
            "a.bat",
            "a.html",
            "a.css",
            "a.less",
            "a.md",
            "a.csv",
            "a.xlsx",
            "a.parquet",
            "a.pdf",
            "a.nim",
            "a.json",
            "a.png",
            ".gitignore",
            "Dockerfile",
            "README",
        ];
        let was = theme::is_light();
        for light in [true, false] {
            crate::theme::set_light(light);
            for name in names {
                let (ink, back) = match mark_of(name) {
                    // A logo's every colour, but a badge's, which what
                    // shows through it tells from the panel.
                    FileMark::Logo(logo) => {
                        let inks: Vec<Ink> = match logo.paint {
                            Paint::One(ink) => vec![ink],
                            Paint::Split(parts) => parts.iter().map(|(_, ink)| *ink).collect(),
                        };
                        for ink in inks {
                            let Some(ink) = logo_ink(ink, false) else {
                                continue;
                            };
                            let contrast = theme::contrast(ink, theme::bg_panel());
                            assert!(
                                logo.under.is_some() || contrast >= LOGO_CONTRAST - 0.01,
                                "{name} (light {light}): {contrast:.2}"
                            );
                        }
                        continue;
                    }
                    FileMark::Tile { hue, .. } => {
                        let alpha = if light { 0.14 } else { 0.24 };
                        let back = theme::mix(theme::bg_panel(), rgb(hue), alpha);
                        (readable_on(rgb(hue), back), back)
                    }
                    FileMark::Glyph { hue: Some(hue), .. } => {
                        (readable(rgb(hue)), theme::bg_panel())
                    }
                    FileMark::Glyph { hue: None, .. } => continue,
                };
                let contrast = theme::contrast(ink, back);
                assert!(
                    contrast >= MIN_CONTRAST - 0.01,
                    "{name} (light {light}): {contrast:.2}"
                );
            }
        }
        crate::theme::set_light(was);
    }
}
