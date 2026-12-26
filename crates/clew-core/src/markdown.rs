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

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};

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

/// What folds in the Markdown `source` as it is written, by its lines from
/// 0: each the line that stays, and the last one it hides. A section folds
/// under its heading, up to the next heading of its level or above, the
/// blank lines after it left in view; a fenced block and a `<details>` fold
/// under their first line, and the line that closes one stays, as a closing
/// brace does. A heading inside a `<details>` folds no further than it, and
/// one in a list or a quote heads nothing.
pub fn folds(source: &str) -> Vec<(usize, usize)> {
    let mut lines = Lines::new(source);
    // Each heading that is no part of another block: its line, its level.
    let mut headings: Vec<(usize, usize)> = Vec::new();
    // The lines of each block of code, and whether it folds.
    let mut code: Vec<(usize, usize, bool)> = Vec::new();
    let mut depth = 0usize;
    for (event, range) in Parser::new_ext(source, options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, .. }) if depth == 0 => {
                headings.push((lines.of(range.start) - 1, level as usize));
                depth += 1;
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                let written = source[range.clone()].trim_end();
                let first = lines.of(range.start) - 1;
                let last = lines.of(range.start + written.len()) - 1;
                code.push((first, last, matches!(kind, CodeBlockKind::Fenced(_))));
                depth += 1;
            }
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    let text: Vec<&str> = source.lines().collect();
    let mut found: Vec<(usize, usize)> = Vec::new();
    for &(first, last, fenced) in &code {
        // (A fence left open runs to the end, with no line to close it.)
        let closed = text.get(last).is_some_and(|line| {
            let line = line.trim_start_matches(|c: char| c == '>' || c.is_whitespace());
            line.starts_with("```") || line.starts_with("~~~")
        });
        let last = last - usize::from(closed && last > first);
        if fenced && last > first {
            found.push((first, last));
        }
    }
    // Each `<details>`: the line it opens on, and the one that closes it.
    let mut details: Vec<(usize, usize)> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    for (at, line) in text.iter().enumerate() {
        if code
            .iter()
            .any(|&(first, last, _)| (first..=last).contains(&at))
        {
            continue;
        }
        let line = line.to_ascii_lowercase();
        let opens = line.matches("<details").count();
        let closes = line.matches("</details").count();
        for _ in closes..opens {
            open.push(at);
        }
        for _ in opens..closes {
            if let Some(first) = open.pop() {
                details.push((first, at));
            }
        }
    }
    for &(first, close) in &details {
        if close > first + 1 {
            found.push((first, close - 1));
        }
    }
    for (nth, &(first, level)) in headings.iter().enumerate() {
        // (A heading in a `<details>` this one is not in ends nothing of
        // it.)
        let inside = |line: usize, &(from, to): &(usize, usize)| from < line && line < to;
        let beside = |line: usize| {
            details
                .iter()
                .all(|of| !inside(line, of) || inside(first, of))
        };
        let next = headings[nth + 1..]
            .iter()
            .find(|&&(line, other)| other <= level && beside(line));
        let mut last = next.map_or(text.len(), |&(line, _)| line).saturating_sub(1);
        // No further than the `<details>` it is in, the innermost.
        let within = details
            .iter()
            .filter(|&&(from, to)| from < first && first < to);
        if let Some(&(_, close)) = within.min_by_key(|&&(from, to)| to - from) {
            last = last.min(close.saturating_sub(1));
        }
        while last > first && text.get(last).is_none_or(|line| line.trim().is_empty()) {
            last -= 1;
        }
        if last > first {
            found.push((first, last));
        }
    }
    // One for a line that heads two: the longest.
    found.sort_unstable_by_key(|&(first, last)| (first, std::cmp::Reverse(last)));
    found.dedup_by_key(|&mut (first, _)| first);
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

    /// The folds of `source`, each as the line that stays and the last it
    /// hides, in the file's own words.
    fn folded(source: &str) -> Vec<String> {
        let lines: Vec<&str> = source.lines().collect();
        folds(source)
            .into_iter()
            .map(|(first, last)| format!("{} … {}", lines[first], lines[last]))
            .collect()
    }

    /// A section folds under its heading up to the next of its level or
    /// above, the blank lines after it left in view: a file of Markdown
    /// folded nowhere in its text, whose headings are not indented.
    #[test]
    fn a_markdown_section_folds_under_its_heading() {
        let source =
            "# Title\n\nIntro.\n\n## One\n\nText.\n\n### Deep\n\nMore.\n\n## Two\n\nLast.\n";
        assert_eq!(
            folded(source),
            [
                "# Title … Last.",
                "## One … More.",
                "### Deep … More.",
                "## Two … Last.",
            ]
        );
        // One with nothing under it folds nothing, and neither does one
        // that is part of a list or a quote.
        assert_eq!(folded("# Alone\n\n# Next\n"), [] as [&str; 0]);
        assert_eq!(
            folded("- # In a list\n\n  text\n\n> # Quoted\n> text\n"),
            [] as [&str; 0]
        );
        // A heading underlined is one too.
        assert_eq!(folded("Title\n=====\n\ntext\n"), ["Title … text"]);
    }

    /// A fenced block folds under its first line, and so does a
    /// `<details>`; the line that closes one stays. What is written in a
    /// block of code is neither a heading nor a tag.
    #[test]
    fn a_fenced_block_and_a_details_fold_to_the_line_that_closes_them() {
        let source = "```sh\n# no heading\n<details>\ncargo build\n```\n\ntext\n";
        assert_eq!(folded(source), ["```sh … cargo build"]);
        // One left open runs to the end.
        assert_eq!(folded("~~~\na\nb\n"), ["~~~ … b"]);
        // One of a single line has nothing to fold.
        assert_eq!(folded("```\n```\n"), [] as [&str; 0]);

        let source =
            "<details>\n<summary>More</summary>\n\n## Inside\n\ntext\n\n</details>\n\nafter\n";
        assert_eq!(
            folded(source),
            ["<details> … ", "## Inside … text"],
            "the heading folds no further than its details"
        );
        // A heading in one ends no section begun before it.
        let source = "## Out\n\ntext\n\n<details>\n\n# In\n\nbody\n\n</details>\n\nafter\n";
        assert_eq!(
            folded(source),
            ["## Out … after", "<details> … ", "# In … body"]
        );
        // One in another, and one on a single line.
        let source =
            "<details>\na\n<details open>\nb\n</details>\nc\n</details>\n<details>x</details>\n";
        assert_eq!(folded(source), ["<details> … c", "<details open> … b"]);
    }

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
