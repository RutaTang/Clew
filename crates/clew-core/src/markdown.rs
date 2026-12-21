//! Markdown files, as the project's graphs read them: the other files each
//! links to. A page is no code — it has no symbols, and nothing calls it —
//! but its links are what it is read with: a rule that points at the file
//! it is about, a README at its guides. They are its imports
//! ([`links`]), under a language key of its own ([`MARKDOWN`]): Markdown is
//! no language of [`crate::highlight`], which has no grammar for it.
//!
//! How a page is drawn is the app's (`src/editor/mddoc.rs`); it parses with
//! the same options ([`options`]), so what a page shows as a link is what
//! the graph has of it.

use std::path::{Path, PathBuf};

use pulldown_cmark::{Event, Options, Parser, Tag};

use crate::imports::RawImport;

/// The key Markdown files are indexed under
/// ([`crate::fs_scan::index_language`]) and their links are resolved as.
pub const MARKDOWN: &str = "markdown";

/// Whether the file at `path` is Markdown, by its name.
pub fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|known| e.eq_ignore_ascii_case(known)))
}

/// A Markdown file's extensions, the commonest first.
const EXTENSIONS: [&str; 3] = ["md", "markdown", "mdx"];

/// What a Markdown file is parsed with: tables, strike-through, task
/// lists, formulas and a head of metadata, as GitHub reads one.
pub fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS
}

/// The files the Markdown `source` links to, each once, at the line of its
/// first link: `module` is the file's path as written — from the linking
/// file's folder, or from the project's top with a leading `/` — without
/// what follows its name ([`file_linked`]). A link out of the project and
/// one to a place in the page itself are none; neither is a picture, which
/// the page shows and does not lead to, nor what is written in code. Links
/// written as HTML (`<a href="docs/guide.md">`) count as Markdown's own do.
pub fn links(source: &str) -> Vec<RawImport> {
    let mut found: Vec<RawImport> = Vec::new();
    let mut lines = Lines::new(source);
    let mut add = |dest: &str, line: usize| {
        if let Some(module) = file_linked(dest)
            && !found.iter().any(|link| link.module == module)
        {
            found.push(RawImport {
                module,
                line,
                is_mod_decl: false,
            });
        }
    };
    for (event, range) in Parser::new_ext(source, options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Link { dest_url, .. }) => add(&dest_url, lines.of(range.start)),
            Event::Html(html) | Event::InlineHtml(html) => {
                let first = lines.of(range.start);
                for (at, href) in hrefs(&html) {
                    let below = html[..at].bytes().filter(|b| *b == b'\n').count();
                    add(href, first + below);
                }
            }
            _ => {}
        }
    }
    found
}

/// The 1-based line of a place in a text, for places asked for in order:
/// each is counted on from the last.
struct Lines<'a> {
    source: &'a str,
    at: usize,
    line: usize,
}

impl<'a> Lines<'a> {
    fn new(source: &'a str) -> Self {
        Lines {
            source,
            at: 0,
            line: 1,
        }
    }

    fn of(&mut self, offset: usize) -> usize {
        let offset = offset.min(self.source.len());
        if offset < self.at {
            // A place before the last: counted from the top.
            self.at = 0;
            self.line = 1;
        }
        let between = &self.source.as_bytes()[self.at..offset];
        self.line += between.iter().filter(|b| **b == b'\n').count();
        self.at = offset;
        self.line
    }
}

/// The address of each `<a href=…>` in `html`, with where its tag begins.
fn hrefs(html: &str) -> Vec<(usize, &str)> {
    let bytes = html.as_bytes();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(open) = html[from..].find('<').map(|i| from + i) {
        from = open + 1;
        let is_anchor = bytes
            .get(open + 1)
            .is_some_and(|b| b.eq_ignore_ascii_case(&b'a'))
            && bytes.get(open + 2).is_some_and(u8::is_ascii_whitespace);
        if !is_anchor {
            continue;
        }
        let close = html[open..].find('>').map_or(html.len(), |i| open + i);
        if let Some(href) = attribute(&html[open + 2..close], "href") {
            found.push((open, href));
        }
        from = close;
    }
    found
}

/// The value of the attribute `name` among a tag's attributes, quoted or
/// bare.
fn attribute<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = attributes;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return None;
        }
        let key_end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '=')
            .unwrap_or(rest.len());
        let key = &rest[..key_end];
        rest = rest[key_end..].trim_start();
        let Some(after) = rest.strip_prefix('=') else {
            // An attribute without a value.
            if key.is_empty() {
                return None;
            }
            continue;
        };
        let after = after.trim_start();
        let (value, left) = match after.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let body = &after[1..];
                let end = body.find(quote).unwrap_or(body.len());
                (&body[..end], body.get(end + 1..).unwrap_or(""))
            }
            _ => {
                let end = after
                    .find(|c: char| c.is_ascii_whitespace())
                    .unwrap_or(after.len());
                (&after[..end], &after[end..])
            }
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(value);
        }
        rest = left;
    }
}

/// Whether a link's address leaves the project: one with a scheme
/// (`https:`, `mailto:`) or a host of its own (`//example.com/x`).
pub fn is_outside(dest: &str) -> bool {
    let dest = dest.trim_start();
    if dest.starts_with("//") {
        return true;
    }
    let Some((scheme, _)) = dest.split_once(':') else {
        return false;
    };
    // A scheme is a letter, then letters, digits, `+`, `-` and `.`; one
    // letter alone is a drive's.
    scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// The file a link's address names, as written: `None` for an address out
/// of the project ([`is_outside`]) and for a place in the page itself
/// (`#usage`). Without what follows the file's name (`#usage`, `?raw=1`),
/// its `./` and a closing `/`, and with its escapes read
/// (`My%20Notes.md`).
pub fn file_linked(dest: &str) -> Option<String> {
    let dest = dest.trim();
    if is_outside(dest) {
        return None;
    }
    let path = dest.split(['#', '?']).next().unwrap_or("");
    let path = unescaped(path);
    let mut path = path.as_str();
    while let Some(rest) = path.strip_prefix("./") {
        path = rest;
    }
    if path.is_empty() {
        return None;
    }
    // A folder, with or without its closing `/` — but the project's top
    // stays `/`.
    let path = match path.trim_end_matches('/') {
        "" => "/",
        trimmed => trimmed,
    };
    Some(path.to_string())
}

/// `text` with its percent-escapes read as the bytes they stand for; one
/// that is no escape stays as written.
fn unescaped(text: &str) -> String {
    if !text.contains('%') {
        return text.to_string();
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |b: u8| char::from(b).to_digit(16);
        if bytes[at] == b'%'
            && let (Some(high), Some(low)) = (
                bytes.get(at + 1).copied().and_then(hex),
                bytes.get(at + 2).copied().and_then(hex),
            )
        {
            out.push((high * 16 + low) as u8);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The files a link to `path` may be to, the likeliest first: the file of
/// that name; a page named without its extension (`guide` for `guide.md`,
/// as a wiki and a site generator write their links); and, of a folder,
/// its README or its index — what a link to a folder shows.
pub fn files_named(path: &Path) -> Vec<PathBuf> {
    let mut named = vec![path.to_path_buf()];
    for extension in EXTENSIONS {
        let mut with = path.as_os_str().to_owned();
        with.push(".");
        with.push(extension);
        named.push(PathBuf::from(with));
    }
    for page in ["README.md", "readme.md", "Readme.md", "index.md"] {
        named.push(path.join(page));
    }
    named
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linked(source: &str) -> Vec<(String, usize)> {
        links(source)
            .into_iter()
            .map(|link| (link.module, link.line))
            .collect()
    }

    fn link(module: &str, line: usize) -> (String, usize) {
        (module.to_string(), line)
    }

    /// A page's links to files are its imports: inline ones, ones by
    /// reference, and ones written as HTML — each file once, at its first
    /// line, without the place in it the link goes to.
    #[test]
    fn a_pages_links_to_files_are_read() {
        let source = "# Market\n\
                      \n\
                      The [market rule](rules/market.md#clearing) takes the\n\
                      [input space](../spaces/input.md) and the [solver].\n\
                      \n\
                      See [the rule again](rules/market.md) and\n\
                      <a href=\"docs/guide.md\">the guide</a>.\n\
                      \n\
                      [solver]: /src/solver.rs \"The solver\"\n";
        assert_eq!(
            linked(source),
            [
                link("rules/market.md", 3),
                link("../spaces/input.md", 4),
                link("/src/solver.rs", 4),
                link("docs/guide.md", 7),
            ]
        );
    }

    /// What leaves the project is no file of it, nor is a place in the
    /// page itself, a picture, or a link written in code.
    #[test]
    fn links_out_of_the_project_are_not_files() {
        let source = "[site](https://example.com/a.md) [mail](mailto:a@b.c)\n\
                      [host](//cdn.example.com/x.md) <https://example.com>\n\
                      [here](#usage) ![shot](docs/shot.png)\n\
                      `[code](in/code.md)`\n\
                      \n\
                      ```md\n[fenced](in/fence.md)\n```\n\
                      \n\
                      <img src=\"logo.png\"> <a name=\"top\"></a>\n\
                      [real](notes.md)\n";
        assert_eq!(linked(source), [link("notes.md", 11)]);
    }

    /// A file's name is read as a browser reads it: escapes, a query, a
    /// leading `./` and a folder's closing `/` are not part of it.
    #[test]
    fn a_links_address_is_read_to_its_file() {
        assert_eq!(
            file_linked("./a/My%20Notes.md?raw=1#top").as_deref(),
            Some("a/My Notes.md")
        );
        assert_eq!(file_linked("docs/").as_deref(), Some("docs"));
        assert_eq!(file_linked("/").as_deref(), Some("/"));
        assert_eq!(file_linked("100%.md").as_deref(), Some("100%.md"));
        assert_eq!(file_linked("  guide.md  ").as_deref(), Some("guide.md"));
        assert_eq!(file_linked("#top"), None);
        assert_eq!(file_linked("?x=1"), None);
        assert_eq!(file_linked("HTTPS://x.dev"), None);
        assert!(is_outside("clew:src/a.rs:3") && is_outside("tel:+1"));
        assert!(!is_outside("notes/a:b.md") && !is_outside("C:/x.md"));
    }

    /// An attribute is found among the others, quoted either way or bare,
    /// whatever its case.
    #[test]
    fn an_anchors_address_is_found_among_its_attributes() {
        let html = "<p><A class=\"x\" HREF='a b.md' id=y>one</a>\n<a\n  href=c.md>two</a><abbr href=\"no.md\">";
        let found: Vec<&str> = hrefs(html).into_iter().map(|(_, href)| href).collect();
        assert_eq!(found, ["a b.md", "c.md"]);
        assert_eq!(attribute(" download href = \"x.md\"", "href"), Some("x.md"));
        assert_eq!(attribute(" hreflang=en", "href"), None);
    }

    #[test]
    fn markdown_files_are_known_by_name() {
        for name in ["README.md", "notes/a.MD", "x.markdown", "page.mdx"] {
            assert!(is_markdown(Path::new(name)), "{name}");
        }
        for name in ["a.rs", "md", "notes.md.bak", "x.rmd"] {
            assert!(!is_markdown(Path::new(name)), "{name}");
        }
        let named = files_named(Path::new("/p/docs/guide"));
        assert_eq!(named[0], Path::new("/p/docs/guide"));
        assert!(named.contains(&PathBuf::from("/p/docs/guide.md")));
        assert!(named.contains(&PathBuf::from("/p/docs/guide/README.md")));
    }
}
