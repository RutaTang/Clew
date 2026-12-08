//! A markdown file read as a document, as GitHub shows a README.
//!
//! iced's reader drops HTML, and READMEs are full of it: the title of one
//! set in a `<div align="center">` was not there at all, nor its logo, nor
//! the bold line under it. Here the HTML a README uses — headings,
//! paragraphs, bold and italic words, code, links, pictures, line breaks,
//! rules, lists, a `<details>`' summary — is read as the markdown it stands
//! for, and what a centred block holds is kept centred. Each code block's
//! lines are highlighted once, as the code view highlights them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use iced::widget::markdown::{self, Bullet, Item};
use pulldown_cmark::{Event, Options, Parser, Tag};

use crate::highlight::HlLine;

/// A markdown document, ready to draw.
#[derive(Debug)]
pub struct Doc {
    /// Its runs of items, in order, each centred or not.
    pub blocks: Vec<Block>,
    /// Each code block's lines, highlighted, by the block's code.
    pub code: HashMap<String, Vec<HlLine>>,
    /// The width an `<img width=…>` asked for, by the picture's address.
    pub widths: HashMap<String, f32>,
    /// The folder the file is in, from the project's top: empty at the
    /// top, else ending in `/`. Its relative links and pictures are read
    /// from there, as GitHub reads them.
    pub dir: String,
    /// Its pictures on the web, by address, each once: downloaded to be
    /// drawn (`app::webpics`).
    pub web: Vec<String>,
    /// Its pictures' sizes, each read from its file once it is drawn.
    sizes: RefCell<HashMap<PathBuf, Option<(f32, f32)>>>,
}

impl Doc {
    /// The size of the picture at `path` in pixels, from its file's head:
    /// `None` for a file that is no picture read here.
    pub fn picture_size(&self, path: &Path) -> Option<(f32, f32)> {
        *self
            .sizes
            .borrow_mut()
            .entry(path.to_path_buf())
            .or_insert_with(|| {
                let size = imagesize::size(path).ok()?;
                (size.width > 0 && size.height > 0)
                    .then_some((size.width as f32, size.height as f32))
            })
    }
}

/// A run of a document's items, centred or not.
#[derive(Debug)]
pub struct Block {
    pub centered: bool,
    pub items: Vec<Item>,
}

/// Read `source`, the markdown file at `rel` in its project.
pub fn parse(source: &str, rel: &str) -> Doc {
    let dir = rel
        .rfind('/')
        .map_or(String::new(), |i| rel[..=i].to_string());
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS;
    let parser = Parser::new_ext(source, options);
    // Each run is read on its own, so each is given the file's link
    // definitions: a `[docs]: …` at the end is used all through it.
    let definitions: String = parser
        .reference_definitions()
        .iter()
        .filter(|(_, def)| !def.dest.contains(['<', '>', '\n']))
        .map(|(label, def)| format!("[{label}]: <{}>\n", def.dest))
        .collect();
    let mut runs = Runs::default();
    let mut at = 0;
    let mut depth = 0usize;
    for (event, range) in parser.into_offset_iter() {
        match event {
            // A block of HTML at the top of the file: read as markdown, and
            // where it opens a centred block, what follows centred until
            // that block is closed.
            Event::Start(Tag::HtmlBlock) => {
                if depth == 0 && range.start >= at {
                    runs.push(&source[at..range.start]);
                    runs.html(&source[range.clone()], Html::Block);
                    at = range.end;
                }
                depth += 1;
            }
            // A tag in a line of text: the markdown it stands for, in the
            // line. A `<br>` the line ends at already breaks it.
            Event::InlineHtml(_) if range.start >= at => {
                runs.push(&source[at..range.start]);
                let line_ends = source[range.end..].starts_with(['\n', '\r']);
                runs.html(&source[range.clone()], Html::Inline { line_ends });
                at = range.end;
            }
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    runs.push(&source[at..]);
    let blocks: Vec<Block> = runs
        .runs
        .into_iter()
        .filter_map(|(centered, text)| {
            let text = if definitions.is_empty() {
                text
            } else {
                format!("{text}\n\n{definitions}")
            };
            let items: Vec<Item> = markdown::parse(&text).collect();
            (!items.is_empty()).then_some(Block { centered, items })
        })
        .collect();
    let mut code = HashMap::new();
    let mut web = Vec::new();
    for block in &blocks {
        highlight_code(&block.items, &mut code);
        web_pictures(&block.items, &mut web);
    }
    Doc {
        blocks,
        code,
        widths: runs.widths,
        dir,
        web,
        sizes: RefCell::default(),
    }
}

/// The pictures on the web among `items`, nested ones too, each once.
fn web_pictures(items: &[Item], web: &mut Vec<String>) {
    for item in items {
        match item {
            Item::Image { url, .. } => {
                let lower = url.to_ascii_lowercase();
                if (lower.starts_with("https://") || lower.starts_with("http://"))
                    && !web.contains(url)
                {
                    web.push(url.clone());
                }
            }
            Item::List { bullets, .. } => {
                for bullet in bullets {
                    let (Bullet::Point { items } | Bullet::Task { items, .. }) = bullet;
                    web_pictures(items, web);
                }
            }
            Item::Quote(items) => web_pictures(items, web),
            _ => {}
        }
    }
}

/// The code blocks among `items`, nested ones too, highlighted into `code`.
fn highlight_code(items: &[Item], code: &mut HashMap<String, Vec<HlLine>>) {
    for item in items {
        match item {
            Item::CodeBlock {
                language,
                code: text,
                ..
            } => {
                code.entry(text.clone()).or_insert_with(|| {
                    // The fence's first word names the language: "rust,ignore",
                    // "js {1,3}".
                    let lang = language.as_deref().and_then(|info| {
                        let word = info
                            .split(|c: char| c == ',' || c == '{' || c.is_whitespace())
                            .next()?;
                        crate::highlight::lang_for_fence(word)
                    });
                    crate::highlight::highlight_lines(text.strip_suffix('\n').unwrap_or(text), lang)
                });
            }
            Item::List { bullets, .. } => {
                for bullet in bullets {
                    let (Bullet::Point { items } | Bullet::Task { items, .. }) = bullet;
                    highlight_code(items, code);
                }
            }
            Item::Quote(items) => highlight_code(items, code),
            _ => {}
        }
    }
}

/// The file rewritten as markdown alone, in runs, each centred or not.
#[derive(Default)]
struct Runs {
    runs: Vec<(bool, String)>,
    /// How deep in a centred block the HTML read so far is: 0 outside one.
    centered: usize,
    /// The links open in the HTML, each with where it goes (`None`: an
    /// anchor, `<a name=…>`, which goes nowhere).
    links: Vec<Option<String>>,
    /// What an HTML block has been read into, not yet added to a run.
    pending: String,
    widths: HashMap<String, f32>,
}

/// How a piece of HTML stands in the file.
#[derive(Clone, Copy)]
enum Html {
    /// A block of its own, between blank lines.
    Block,
    /// A tag in a line of text; `line_ends`: the line ends right after it.
    Inline { line_ends: bool },
}

/// The HTML elements that hold a block: what is in one opened centred is
/// centred, and the block nests through them.
const HOLDERS: [&str; 12] = [
    "div", "p", "center", "section", "details", "h1", "h2", "h3", "h4", "h5", "h6", "article",
];

impl Runs {
    /// Add markdown to the run being written: a new run where the
    /// centring changed.
    fn push(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // Blank lines between two blocks are no run of their own: a logo's
        // centred block and the centred title after it are one run.
        if text.trim().is_empty() {
            if let Some((_, run)) = self.runs.last_mut() {
                run.push_str(text);
            }
            return;
        }
        let centered = self.centered > 0;
        match self.runs.last_mut() {
            Some((c, run)) if *c == centered => run.push_str(text),
            _ => self.runs.push((centered, text.to_string())),
        }
    }

    /// What an HTML block was read into, as its own markdown blocks: each
    /// line trimmed (an indented one is code in markdown), one blank line
    /// at most between them.
    fn flush(&mut self) {
        let pending = std::mem::take(&mut self.pending);
        let mut out = String::new();
        let mut blank = true;
        for line in pending.lines().map(str::trim) {
            if line.is_empty() {
                if !blank {
                    out.push('\n');
                }
                blank = true;
            } else {
                out.push_str(line);
                out.push('\n');
                blank = false;
            }
        }
        let out = out.trim();
        if !out.is_empty() {
            self.push(&format!("\n\n{out}\n\n"));
        }
    }

    /// Read `html` as markdown.
    fn html(&mut self, html: &str, how: Html) {
        let mut rest = html;
        while !rest.is_empty() {
            if let Some(after) = rest.strip_prefix("<!--") {
                rest = after.find("-->").map_or("", |i| &after[i + 3..]);
                continue;
            }
            if let Some(tag) = HtmlTag::read(rest) {
                rest = &rest[tag.len..];
                self.tag(&tag, how);
                continue;
            }
            // Words, up to the next tag; a '<' that opens none is a word.
            // Looked for past their first character whole: one byte on is
            // inside a character of more than one, and no place to cut at.
            let first = rest.chars().next().map_or(0, char::len_utf8);
            let end = rest[first..].find('<').map_or(rest.len(), |i| i + first);
            let words = &rest[..end];
            rest = &rest[end..];
            match how {
                // Spaces and line ends in HTML are one space.
                Html::Block => {
                    let lead = words.starts_with(char::is_whitespace);
                    let trail = words.ends_with(char::is_whitespace);
                    let inner = words.split_whitespace().collect::<Vec<_>>().join(" ");
                    if lead && !self.pending.ends_with([' ', '\n']) {
                        self.pending.push(' ');
                    }
                    self.pending.push_str(&inner);
                    if trail && !inner.is_empty() {
                        self.pending.push(' ');
                    }
                }
                Html::Inline { .. } => self.pending.push_str(words),
            }
        }
        match how {
            Html::Block => self.flush(),
            Html::Inline { .. } => {
                let pending = std::mem::take(&mut self.pending);
                self.push(&pending);
            }
        }
    }

    /// The markdown one tag stands for, and the centring it opens or closes.
    fn tag(&mut self, tag: &HtmlTag, how: Html) {
        let name = tag.name.as_str();
        let block = matches!(how, Html::Block);
        let holder = HOLDERS.contains(&name);
        if block && holder && !tag.closing {
            if self.centered > 0 {
                self.centered += 1;
            } else if name == "center"
                || tag
                    .attr("align")
                    .is_some_and(|a| a.eq_ignore_ascii_case("center"))
            {
                // What came before is not centred.
                self.flush();
                self.centered = 1;
            }
        }
        let words: String = match (name, tag.closing) {
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                let level = usize::from(name.as_bytes()[1] - b'0');
                format!("\n\n{} ", "#".repeat(level))
            }
            ("summary", false) => "\n\n**".into(),
            ("summary", true) => "**\n\n".into(),
            (
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "div" | "center" | "section"
                | "article" | "details" | "table" | "tr" | "ul" | "ol" | "figure" | "blockquote",
                _,
            ) => "\n\n".into(),
            ("td" | "th", false) => " ".into(),
            ("li", false) => "\n- ".into(),
            ("li", true) => "\n".into(),
            ("hr", _) => "\n\n***\n\n".into(),
            ("br", _) => {
                let line = self.pending.rsplit('\n').next().unwrap_or("");
                match how {
                    _ if line.trim().is_empty() && block => "\n".into(),
                    // A break in a line: markdown's own, a '\' before its end.
                    Html::Inline { line_ends: true } => "\\".into(),
                    _ => "\\\n".into(),
                }
            }
            ("b" | "strong", _) => "**".into(),
            ("i" | "em", _) => "*".into(),
            ("code" | "kbd" | "tt" | "samp", _) => "`".into(),
            ("del" | "s" | "strike", _) => "~~".into(),
            ("a", false) => {
                let href = tag
                    .attr("href")
                    .filter(|h| !h.is_empty() && !h.contains(['<', '>', '\n']))
                    .map(str::to_string);
                let opens = if href.is_some() { "[" } else { "" };
                self.links.push(href);
                opens.into()
            }
            ("a", true) => match self.links.pop().flatten() {
                Some(href) => format!("](<{href}>)"),
                None => String::new(),
            },
            ("img", _) => match tag.attr("src").filter(|s| !s.contains(['<', '>', '\n'])) {
                Some(src) if !src.is_empty() => {
                    if let Some(width) = tag.attr("width").and_then(pixels) {
                        self.widths.insert(src.to_string(), width);
                    }
                    let alt: String = tag
                        .attr("alt")
                        .unwrap_or("")
                        .chars()
                        .filter(|c| !matches!(c, '[' | ']' | '\n'))
                        .collect();
                    format!("![{alt}](<{src}>)")
                }
                _ => String::new(),
            },
            _ => String::new(),
        };
        self.pending.push_str(&words);
        if block && holder && tag.closing && self.centered > 0 {
            if self.centered == 1 {
                // The centred block's own words, centred.
                self.flush();
            }
            self.centered -= 1;
        }
    }
}

/// A width in pixels, as `<img width=…>` gives one: `120` or `120px`; a
/// share of the page (`50%`) is none.
fn pixels(width: &str) -> Option<f32> {
    let n: f32 = width.trim().trim_end_matches("px").parse().ok()?;
    (n.is_finite() && n > 0.0).then_some(n)
}

/// An HTML tag: its name, lower-cased, whether it closes, its attributes,
/// and how long it is.
struct HtmlTag {
    name: String,
    closing: bool,
    attrs: Vec<(String, String)>,
    len: usize,
}

impl HtmlTag {
    /// The tag `text` starts with, if it starts with one.
    fn read(text: &str) -> Option<HtmlTag> {
        let bytes = text.as_bytes();
        if bytes.first() != Some(&b'<') {
            return None;
        }
        let mut i = 1;
        let closing = bytes.get(1) == Some(&b'/');
        if closing {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
            i += 1;
        }
        if i == start || !bytes[start].is_ascii_alphabetic() {
            return None;
        }
        let name = text[start..i].to_ascii_lowercase();
        let mut attrs = Vec::new();
        loop {
            while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
                i += 1;
            }
            match bytes.get(i) {
                None => return None,
                Some(b'>') => {
                    i += 1;
                    break;
                }
                _ => {}
            }
            let key_start = i;
            while i < bytes.len()
                && !bytes[i].is_ascii_whitespace()
                && !matches!(bytes[i], b'=' | b'>' | b'/')
            {
                i += 1;
            }
            let key = text[key_start..i].to_ascii_lowercase();
            let mut value = String::new();
            if bytes.get(i) == Some(&b'=') {
                i += 1;
                match bytes.get(i) {
                    Some(&quote @ (b'"' | b'\'')) => {
                        let end = text[i + 1..].find(quote as char)? + i + 1;
                        value = text[i + 1..end].to_string();
                        i = end + 1;
                    }
                    _ => {
                        let value_start = i;
                        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>'
                        {
                            i += 1;
                        }
                        value = text[value_start..i].to_string();
                    }
                }
            }
            if !key.is_empty() {
                attrs.push((key, value));
            }
        }
        Some(HtmlTag {
            name,
            closing,
            attrs,
            len: i,
        })
    }

    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.trim())
    }
}

/// Where a link in the file at `dir` goes, from the project's top: a
/// relative one read from the file's folder, as GitHub reads it; one from
/// the repository's top (`/docs/x.md`) from the project's; anything else —
/// a web address, an anchor in the page — as written.
pub fn resolve_link(dir: &str, url: &str) -> String {
    if url.contains("://") || url.starts_with('#') || url.contains(':') {
        return url.to_string();
    }
    let (path, fragment) = match url.split_once('#') {
        Some((path, fragment)) => (path, Some(fragment)),
        None => (url, None),
    };
    let path = match path.strip_prefix('/') {
        Some(from_top) => Some(from_top.to_string()),
        None => normalize(&format!("{dir}{path}")),
    };
    match (path, fragment) {
        (Some(path), Some(fragment)) => format!("{path}#{fragment}"),
        (Some(path), None) => path,
        // Out of the project: as written, for the opener to refuse.
        (None, _) => url.to_string(),
    }
}

/// The project file a picture at `url` in the file at `dir` is: `None`
/// for one on the web, and for one outside the project.
pub fn picture_in_project(dir: &str, url: &str) -> Option<String> {
    if url.contains(':') || url.starts_with("//") {
        return None;
    }
    let path = url.split(['?', '#']).next()?;
    let rel = match path.strip_prefix('/') {
        Some(from_top) => normalize(from_top)?,
        None => normalize(&format!("{dir}{path}"))?,
    };
    clew_core::statefile::safe_rel(&rel).then_some(rel)
}

/// `path` with its `.` and `..` read: `None` where it climbs out of the
/// project.
fn normalize(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::markdown::HeadingLevel;

    /// The words of a paragraph or heading, as they would be shown.
    fn words(text: &markdown::Text) -> String {
        let style = crate::theme::document_markdown_settings_at(16.0).style;
        text.spans(style)
            .iter()
            .map(|s| s.text.to_string())
            .collect()
    }

    /// A README's centred title block — a heading and a bold line in a
    /// `<div align="center">` — is there, centred; the badges above it
    /// are pictures, each with the link round it.
    #[test]
    fn a_centred_html_title_is_read_and_centred() {
        let doc = parse(
            "[![Crates.io](https://img.shields.io/crates/v/x)](https://crates.io/crates/x)\n\
             [![Docs](https://img.shields.io/badge/docs-blue)](https://docs.rs/x)\n\
             <div align=\"center\">\n  <h1>nano-vectordb-rs</h1>\n  \
             <p><strong>A simple vector database</strong></p>\n</div>\n\n\
             ## Installation\n\nRun it.\n",
            "README.md",
        );
        assert_eq!(doc.blocks.len(), 3, "{doc:#?}");
        assert!(!doc.blocks[0].centered);
        let pictures: Vec<&str> = doc.blocks[0]
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Image { url, .. } => Some(url.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            pictures,
            [
                "https://img.shields.io/crates/v/x",
                "https://img.shields.io/badge/docs-blue"
            ]
        );
        let title = &doc.blocks[1];
        assert!(title.centered);
        match &title.items[..] {
            [Item::Heading(HeadingLevel::H1, h), Item::Paragraph(p)] => {
                assert_eq!(words(h), "nano-vectordb-rs");
                assert_eq!(words(p), "A simple vector database");
            }
            other => panic!("{other:#?}"),
        }
        assert!(!doc.blocks[2].centered);
        assert!(matches!(
            doc.blocks[2].items[0],
            Item::Heading(HeadingLevel::H2, _)
        ));
    }

    /// A centred block opened in one HTML block and closed in another
    /// centres the markdown between them; a logo's width is kept.
    #[test]
    fn markdown_between_a_centred_block_and_its_end_is_centred() {
        let doc = parse(
            "<p align=\"center\">\n<img src=\"docs/logo.png\" width=\"120\" alt=\"Logo\">\n</p>\n\n\
             <div align=\"center\">\n\n# Tea\n\nBrews it.\n\n</div>\n\nAfter.\n",
            "README.md",
        );
        let centred: Vec<bool> = doc.blocks.iter().map(|b| b.centered).collect();
        assert_eq!(centred, [true, false], "{doc:#?}");
        let items = &doc.blocks[0].items;
        assert!(matches!(&items[0], Item::Image { url, .. } if url == "docs/logo.png"));
        assert!(matches!(&items[1], Item::Heading(HeadingLevel::H1, h) if words(h) == "Tea"));
        assert_eq!(doc.widths.get("docs/logo.png"), Some(&120.0));
        assert!(matches!(&doc.blocks[1].items[0], Item::Paragraph(p) if words(p) == "After."));
    }

    /// HTML in a line of text is the markdown it stands for: bold words,
    /// a link, a break that keeps one paragraph.
    #[test]
    fn html_in_a_line_is_its_markdown() {
        let doc = parse(
            "Made <b>fast</b> by <a href=\"https://x.dev\">us</a>.<br>\nNext line.\n",
            "README.md",
        );
        match &doc.blocks[0].items[..] {
            [Item::Paragraph(p)] => {
                assert_eq!(words(p), "Made fast by us.\nNext line.");
                let style = crate::theme::document_markdown_settings_at(16.0).style;
                let spans = p.spans(style);
                let fast = spans.iter().find(|s| s.text == "fast").unwrap();
                assert_eq!(fast.font.map(|f| f.weight), Some(iced::font::Weight::Bold));
                let us = spans.iter().find(|s| s.text == "us").unwrap();
                assert_eq!(us.link.as_deref(), Some("https://x.dev"));
            }
            other => panic!("{other:#?}"),
        }
    }

    /// Words in HTML need not be ASCII: a link's 简体中文 in a centred
    /// block, bold words of Chinese in a line, an accent after a tag. The
    /// next tag was looked for one byte into the words, which is inside
    /// such a character — and the window ended with the project whose
    /// README linked its translations.
    #[test]
    fn words_in_html_need_not_be_ascii() {
        let style = crate::theme::document_markdown_settings_at(16.0).style;
        let doc = parse(
            "<p align=\"center\">\n  <a href=\"https://x.dev/en\">English</a>&nbsp;&nbsp;\n  \
             <a href=\"https://x.dev/zh\">简体中文</a>\n</p>\n\n\
             读 <b>文档</b>。<br>\nPuis <i>étape</i> deux.\n",
            "README.md",
        );
        assert!(doc.blocks[0].centered, "{doc:#?}");
        let link_of = |text: &str| -> Option<String> {
            doc.blocks.iter().flat_map(|b| &b.items).find_map(|item| {
                let Item::Paragraph(p) = item else {
                    return None;
                };
                p.spans(style)
                    .iter()
                    .find(|s| s.text == text)
                    .and_then(|s| s.link.clone())
            })
        };
        assert_eq!(link_of("English").as_deref(), Some("https://x.dev/en"));
        assert_eq!(link_of("简体中文").as_deref(), Some("https://x.dev/zh"));
        let line = doc
            .blocks
            .iter()
            .flat_map(|b| &b.items)
            .find_map(|item| match item {
                Item::Paragraph(p) if words(p).starts_with('读') => Some(p),
                _ => None,
            })
            .expect("the line of text");
        assert_eq!(words(line), "读 文档。\nPuis étape deux.");
        let bold = line.spans(style);
        let bold = bold
            .iter()
            .find(|s| s.text == "文档")
            .expect("the bold words");
        assert_eq!(bold.font.map(|f| f.weight), Some(iced::font::Weight::Bold));
        // Nor does anything else about a tag: whatever is around one, in
        // any place, is read to its end.
        for odd in [
            "简",
            "<简",
            "<<简>",
            "</简>",
            "<b>简",
            "简<b",
            "<a href='简'>简</a>简",
            "<a 简=\"é\" é>é</a>",
            "<!--简-->é<!--é",
            "<img alt=é src=简.png>",
            "é<br>é<br/>é",
            "<div align=\"center\">é\n\n简\n\n</div>é",
            "😀<b>😀</b>😀",
        ] {
            let _ = parse(odd, "README.md");
            let _ = parse(&format!("{odd}\n\n{odd} text {odd}\n"), "README.md");
        }
    }

    /// Every markdown file under the folder `MD_PROBE` names, read: to
    /// see that none ends the reader. Not a test of anything; without it,
    /// it passes.
    #[test]
    #[ignore = "needs MD_PROBE"]
    fn probe_every_markdown_file_of_a_folder() {
        let Some(root) = std::env::var_os("MD_PROBE").map(std::path::PathBuf::from) else {
            eprintln!("skipped: MD_PROBE is not set");
            return;
        };
        let mut folders = vec![root.clone()];
        let (mut read, mut failed) = (0usize, Vec::new());
        while let Some(folder) = folders.pop() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    if !matches!(name.as_str(), ".git" | "target" | "node_modules") {
                        folders.push(path);
                    }
                    continue;
                }
                let markdown = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    matches!(e.to_ascii_lowercase().as_str(), "md" | "markdown" | "mdx")
                });
                if !kind.is_file() || !markdown {
                    continue;
                }
                let Ok(source) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let rel = path
                    .strip_prefix(&root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                read += 1;
                if std::panic::catch_unwind(|| parse(&source, &rel)).is_err() {
                    failed.push(rel);
                }
            }
        }
        eprintln!(
            "{read} markdown files read, {} ended the reader",
            failed.len()
        );
        assert!(failed.is_empty(), "{failed:#?}");
    }

    /// A link defined at the end of the file is used in a run read on its
    /// own; a code block is highlighted by its fence's language.
    #[test]
    fn definitions_reach_every_run_and_code_is_highlighted() {
        let doc = parse(
            "<div align=\"center\">\n\n[Docs][docs]\n\n</div>\n\n\
             ```rust,ignore\nfn main() {}\n```\n\n[docs]: https://docs.rs/x\n",
            "README.md",
        );
        let link = match &doc.blocks[0].items[0] {
            Item::Paragraph(p) => {
                let style = crate::theme::document_markdown_settings_at(16.0).style;
                p.spans(style).iter().find_map(|s| s.link.clone())
            }
            other => panic!("{other:#?}"),
        };
        assert_eq!(link.as_deref(), Some("https://docs.rs/x"));
        let lines = doc.code.get("fn main() {}\n").expect("highlighted");
        assert_eq!(lines.len(), 1);
        assert!(
            lines[0]
                .spans
                .iter()
                .any(|(t, style)| t == "fn" && style.is_some()),
            "{lines:?}"
        );
    }

    /// A relative link is read from the file's folder, one from the top
    /// from the project's; a web address, an anchor, and one out of the
    /// project are as written. A picture out of the project, or on the
    /// web, is no file of it.
    #[test]
    fn links_and_pictures_are_read_from_the_files_folder() {
        assert_eq!(resolve_link("docs/", "guide.md"), "docs/guide.md");
        assert_eq!(resolve_link("docs/", "../LICENSE"), "LICENSE");
        assert_eq!(resolve_link("docs/", "./api.md#L4"), "docs/api.md#L4");
        assert_eq!(resolve_link("docs/", "/src/lib.rs"), "src/lib.rs");
        assert_eq!(resolve_link("", "https://x.dev/a"), "https://x.dev/a");
        assert_eq!(resolve_link("docs/", "#install"), "#install");
        assert_eq!(resolve_link("", "../../etc/passwd"), "../../etc/passwd");
        assert_eq!(
            picture_in_project("docs/", "img/a.png?raw=true"),
            Some("docs/img/a.png".into())
        );
        assert_eq!(
            picture_in_project("", "/assets/logo.svg"),
            Some("assets/logo.svg".into())
        );
        assert_eq!(picture_in_project("", "../outside.png"), None);
        assert_eq!(picture_in_project("", "https://x.dev/a.png"), None);
        assert_eq!(picture_in_project("", "data:image/png;base64,AAAA"), None);
    }
}
