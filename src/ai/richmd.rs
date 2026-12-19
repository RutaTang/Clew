//! Splits an LLM markdown explanation into renderable segments, finds the
//! formulas in its prose, and defines the cache keys of its diagrams.
//!
//! iced's markdown widget renders prose, headings, lists and code, but not
//! math or mermaid diagrams. So we split the source into [`Segment`]s:
//! ordinary markdown runs (handed to the markdown widget, which wraps and
//! styles them) interleaved with code and with diagrams, which
//! `mermaid-rs-renderer` draws to SVG in-process ([`crate::render`]), each
//! keyed by a content hash so that it is drawn at most once and cached on
//! disk.
//!
//! A formula stays in its prose, as the word that stands for it
//! ([`crate::formula`]): in its line, its list, its table. Parted from it,
//! each line with a formula in it was a row of pieces side by side — a long
//! paragraph squeezed its later pieces into columns a letter wide, a page of
//! blank under its first words — and a list lost its numbers.
//!
//! Math follows Pandoc's `tex_math_dollars` rules, so prose about money or
//! shell variables stays prose ([`between_dollars`]): `$…$` needs a non-space
//! character just inside both delimiters and a closing `$` not followed by a
//! digit (`$5 and $10`, `$PATH and $HOME` are text), `\$` is a literal dollar,
//! and code — fenced blocks (backticks or tildes) and inline code spans — is
//! never scanned. LaTeX's own `\(…\)`, `\[…\]` and
//! `\begin{align}…\end{align}` are read too ([`bracketed`]).

use std::borrow::Cow;
use std::ops::Range;
use std::path::{Path, PathBuf};

use clew_voice::say;

use crate::formula::{self, Formula};
use crate::incremental::{Version, content_hash};

fn svg_dir(store: &Path) -> PathBuf {
    store.join("svg")
}

fn svg_path(store: &Path, key: Version) -> PathBuf {
    svg_dir(store).join(format!("{key}.svg"))
}

/// Load a previously generated raw SVG for `key`, if cached on disk.
pub fn load_raw(store: &Path, key: Version) -> Option<String> {
    clew_core::statefile::read(&svg_path(store, key))
}

/// Persist a raw SVG for `key` (best-effort; ignored on error).
pub fn store_raw(store: &Path, key: Version, raw: &str) {
    let _ = clew_core::statefile::write_atomic(&svg_path(store, key), raw.as_bytes());
}

/// One piece of a line that mixes prose with `$…$` math.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Inline<'a> {
    Text(&'a str),
    Math(&'a str),
}

/// A top-level piece of an explanation, rendered in document order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    /// Ordinary markdown (headings, prose, lists, inline code): `text`, each
    /// formula in it the word that stands for it ([`Formula::word`]),
    /// and those `formulas`, to be typeset.
    Markdown {
        text: String,
        formulas: Vec<Formula>,
    },
    /// Mermaid diagram source.
    Mermaid(String),
    /// A fenced code block: its language tag and source, highlighted natively
    /// with clew's own tree-sitter pipeline when prepared.
    Code { lang: String, code: String },
}

impl Segment {
    /// The formulas in it.
    pub fn formulas(&self) -> &[Formula] {
        match self {
            Segment::Markdown { formulas, .. } => formulas,
            Segment::Mermaid(_) | Segment::Code { .. } => &[],
        }
    }
}

/// A diagram that needs an SVG render, with its stable cache key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renderable {
    pub key: Version,
    pub src: String,
}

/// Cache key for a mermaid render.
pub fn mermaid_key(src: &str) -> Version {
    content_hash(format!("mermaid:{src}").as_bytes())
}

/// Every diagram across `segments`, de-duplicated by key.
pub fn renderables(segments: &[Segment]) -> Vec<Renderable> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for segment in segments {
        if let Segment::Mermaid(src) = segment
            && seen.insert(mermaid_key(src))
        {
            out.push(Renderable {
                key: mermaid_key(src),
                src: src.clone(),
            });
        }
    }
    out
}

/// Turn `` `path:line` `` / `` `path` `` inline-code citations into markdown
/// links (``[`path:line`](<clew:rel:line>)``) so they become clickable jumps.
/// `resolve` maps a candidate path to a real project rel (exact rel, or a
/// unique basename like `theme.rs`) — only those are linkified, so type names
/// like `Vec<String>` stay code chips. Fenced blocks (backticks or tildes) are
/// left untouched.
///
/// The code span stays INSIDE the link text: as plain link text,
/// `pkg/__init__.py` rendered as a bold "init.py" (`__…__` is emphasis) and
/// lost its code style. The destination is written in angle brackets, which
/// CommonMark allows to contain spaces, so a path with a space stays one link
/// and reaches the click handler exactly as the project names it.
pub fn linkify_citations(md: &str, resolve: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(md.len());
    let mut fence: Option<(u8, usize)> = None;
    for (i, line) in md.lines().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        match fence {
            Some((ch, n)) => {
                if fence_closes(line, ch, n) {
                    fence = None;
                }
                out.push_str(line);
                continue;
            }
            None => {
                if let Some((ch, n, _)) = fence_open(line) {
                    fence = Some((ch, n));
                    out.push_str(line);
                    continue;
                }
            }
        }
        let spans = code_spans(line);
        // Each citation found: where it is, what it says, where it goes.
        let mut cited: Vec<(usize, usize, &str, String)> = Vec::new();
        for &(start, end) in &spans {
            let run = line[start..].bytes().take_while(|&b| b == b'`').count();
            let code = &line[start + run..end - run];
            // Already a link's text (`[`x`](…)`): leave it alone.
            let in_link = line[..start].ends_with('[') && line[end..].starts_with("](");
            if in_link {
                continue;
            }
            if let Some(target) = citation_target(code, &resolve) {
                cited.push((start, end, code, target));
            }
        }
        // A citation written in brackets, `[src/app.rs:12]`, where the code
        // span was asked for: a link too, not text in brackets. Not a
        // link's text (`[x](…)`, `[x][y]`), an image's, a footnote's
        // (`[^1]`), or what a code span holds.
        for (open, _) in line.match_indices('[') {
            let Some(len) = line[open + 1..].find(']') else {
                continue;
            };
            let close = open + 1 + len;
            let inside = &line[open + 1..close];
            let before = line[..open].chars().next_back();
            let after = line[close + 1..].chars().next();
            if inside.contains(['[', '`', '^'])
                || matches!(before, Some('!' | '[' | ']'))
                || matches!(after, Some('(' | '[' | ']' | ':'))
                || spans.iter().any(|&(s, e)| s < close + 1 && open < e)
            {
                continue;
            }
            if let Some(target) = citation_target(inside, &resolve) {
                cited.push((open, close + 1, inside, target));
            }
        }
        cited.sort_by_key(|&(start, ..)| start);
        let mut last = 0;
        for (start, end, said, target) in cited {
            if start < last {
                continue;
            }
            out.push_str(&line[last..start]);
            out.push('[');
            if line[start..].starts_with('`') {
                out.push_str(&line[start..end]);
            } else {
                // In a code span of its own, as the asked-for form is.
                out.push('`');
                out.push_str(said);
                out.push('`');
            }
            out.push_str("](<clew:");
            out.push_str(&target);
            out.push_str(">)");
            last = end;
        }
        out.push_str(&line[last..]);
    }
    if md.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// If an inline-code span reads as a citation of a real project file, return
/// the `rel[:line]` jump target (a `path:12-34` range collapses to its start).
fn citation_target(code: &str, resolve: &impl Fn(&str) -> Option<String>) -> Option<String> {
    let code = code.trim();
    // Spaces are fine (the resolver only answers for real project paths);
    // line breaks and angle brackets cannot appear in the link destination.
    if code.is_empty() || code.contains(['\n', '\r', '<', '>']) {
        return None;
    }
    // Split a trailing :line or :line-line; the remainder must be a project file.
    let (path, line) = match code.rsplit_once(':') {
        Some((p, nums)) => {
            let start = nums.split('-').next().unwrap_or("");
            match start.parse::<usize>() {
                Ok(n) if !nums.split('-').any(|s| s.parse::<usize>().is_err()) => (p, Some(n)),
                _ => (code, None),
            }
        }
        None => (code, None),
    };
    let rel = resolve(path)?;
    if rel.contains(['\n', '\r', '<', '>']) {
        return None;
    }
    Some(match line {
        Some(n) => format!("{rel}:{n}"),
        None => rel,
    })
}

/// A fenced-code opening line: the fence byte (`` ` `` or `~`), its run
/// length, and the info string. CommonMark: three or more backticks or tildes
/// (indentation is tolerated — model output nests fences in list items); a
/// backtick fence's info string may not itself contain a backtick.
pub(crate) fn fence_open(line: &str) -> Option<(u8, usize, &str)> {
    let t = line.trim_start();
    let ch = *t.as_bytes().first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let n = t.bytes().take_while(|&b| b == ch).count();
    if n < 3 {
        return None;
    }
    let info = t[n..].trim();
    if ch == b'`' && info.contains('`') {
        return None;
    }
    Some((ch, n, info))
}

/// Whether `line` closes a fence opened with `n` × `ch`: the same character,
/// at least as many of them, and nothing else on the line.
pub(crate) fn fence_closes(line: &str, ch: u8, n: usize) -> bool {
    let t = line.trim();
    let m = t.bytes().take_while(|&b| b == ch).count();
    m >= n && m == t.len()
}

#[cfg(test)]
thread_local! {
    /// Work done by the math scan's searches on this thread: one step per
    /// backtick run, closing `$` or byte of a candidate span a search
    /// examines. The tests bound it by the line's length — every one of those
    /// searches once rescanned the line from each candidate, quadratic on the
    /// UI thread over text a model wrote — and a count, unlike a timing,
    /// cannot be blurred by a slow machine. Per thread, so tests running in
    /// parallel keep apart.
    static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Bytes of text the math scan built a per-byte link table for
    /// ([`Literals::link_at`], sixteen bytes per byte) on this thread.
    static LINK_TABLE_BYTES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Count one step of the math scan's work (`STEPS`, in tests only).
#[inline]
fn step() {
    #[cfg(test)]
    STEPS.with(|steps| steps.set(steps.get() + 1));
}

/// Byte ranges `[start, end)` of the inline code spans in `line`, delimiters
/// included. CommonMark: a run of N backticks opens a span that the next run
/// of exactly N backticks closes; a run without such a partner is literal
/// text, and so is a backslash-escaped backtick.
///
/// Linear in the line: each run's partner is looked up in a table filled in
/// one pass from the right. Searching the rest of the line from every run
/// was quadratic — a line of backslash-escaped backtick pairs, none of which
/// has a partner, searched to its end from each one.
fn code_spans(line: &str) -> Vec<(usize, usize)> {
    let b = line.as_bytes();
    // The line's maximal backtick runs, as (start, length).
    let mut runs = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let n = b[i..].iter().take_while(|&&c| c == b'`').count();
        if n > 0 {
            runs.push((i, n));
        }
        i += n.max(1);
    }
    // What a run opens: all of it — or, when a backslash escapes its first
    // backtick, the rest (nothing, for a lone one).
    let opens = |(start, n): (usize, usize)| {
        if start > 0 && b[start - 1] == b'\\' {
            (start + 1, n - 1)
        } else {
            (start, n)
        }
    };
    // `partner[r]`: the first later run exactly as long as what run `r`
    // opens, which closes it. `nearest[n]` is the nearest run of length `n`
    // right of the one being filled in; no run is empty, so an escaped lone
    // backtick gets none.
    let longest = runs.iter().map(|&(_, n)| n).max().unwrap_or(0);
    let mut nearest = vec![None; longest + 1];
    let mut partner = vec![None; runs.len()];
    for (r, &run) in runs.iter().enumerate().rev() {
        step();
        partner[r] = nearest[opens(run).1];
        nearest[run.1] = Some(r);
    }
    let mut out = Vec::new();
    let mut r = 0;
    while r < runs.len() {
        step();
        match partner[r] {
            Some(p) => {
                let (at, n) = runs[p];
                out.push((opens(runs[r]).0, at + n));
                // The runs in between are inside the span.
                r = p + 1;
            }
            None => r += 1,
        }
    }
    out
}

/// Byte mask of `text` marking what is literal to the math scan — a `$` there
/// is not math: inline code spans, and link destinations — a cited
/// `src/routes/$lang.$slug.tsx` (`linkify_citations` writes it as a
/// destination too) is a path, and reading `$lang.$` as math broke the link it
/// was in. See [`literal_regions`].
///
/// The mask alone: the display-math scan runs this over a whole prose run
/// and has no use for which link a byte belongs to. It built that table too
/// (sixteen bytes per byte of prose) and threw it away.
fn code_mask(text: &str) -> Vec<bool> {
    mark_literals(text, |_| {})
}

/// One inline link of a line, as the math scan needs it: where its text opens
/// (the `[`, or the `]` when none opens it), and where its destination opens
/// (the `(`) and ends (just past the `)`). Offsets into the scanned text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LinkSpan {
    text: usize,
    open: usize,
    end: usize,
}

/// What the math scan reads as literal in a text ([`literal_regions`]).
struct Literals {
    /// [`code_mask`]: inline code spans and link destinations.
    mask: Vec<bool>,
    /// The inline links, in order; their destinations are disjoint.
    links: Vec<LinkSpan>,
    /// For each byte, the link in `links` whose destination holds it.
    link_at: Vec<Option<usize>>,
}

/// [`code_mask`], the links whose destinations it marks, and which link each
/// of those bytes belongs to: math may hold a link only whole
/// ([`math_blocker`]), and with each byte's link recorded that is read off
/// per byte instead of searched for.
fn literal_regions(text: &str) -> Literals {
    #[cfg(test)]
    LINK_TABLE_BYTES.with(|bytes| bytes.set(bytes.get() + text.len()));
    let mut link_at = vec![None; text.len()];
    let mut links = Vec::new();
    let mask = mark_literals(text, |link| {
        link_at[link.open..link.end].fill(Some(links.len()));
        links.push(link);
    });
    Literals {
        mask,
        links,
        link_at,
    }
}

/// [`code_mask`] of `text`, handing each inline link found on the way to
/// `on_link` (its offsets into `text`), in order. Computed line by line —
/// model output does not break a span or a link across lines.
fn mark_literals(text: &str, mut on_link: impl FnMut(LinkSpan)) -> Vec<bool> {
    let mut mask = vec![false; text.len()];
    let mut base = 0;
    for line in text.split_inclusive('\n') {
        let mut code = vec![false; line.len()];
        for (s, e) in code_spans(line) {
            code[s..e].fill(true);
        }
        for link in link_destinations(line, &code) {
            mask[base + link.open..base + link.end].fill(true);
            on_link(LinkSpan {
                text: base + link.text,
                open: base + link.open,
                end: base + link.end,
            });
        }
        for (k, &c) in code.iter().enumerate() {
            mask[base + k] |= c;
        }
        base += line.len();
    }
    mask
}

/// `line`'s inline links: each `](` outside the code spans `code` (a byte
/// mask) that opens a valid destination — `(<…>)` up to its `>` (CommonMark
/// lets that form hold spaces), or a bare destination up to the `)` that
/// balances its `(`, which it may not reach across whitespace. A `](` that
/// opens no valid destination is no link.
///
/// Linear in the line: the `)` balancing every `(` (and the `[` every `]`
/// closes) is found in one pass with a stack beforehand. Scanning forward
/// from each `](` for its balancing `)` was quadratic — a run of `](` with no
/// `)` scanned to the end of the line from every one — and this runs on the
/// UI thread over model output, which repository text can steer.
fn link_destinations(line: &str, code: &[bool]) -> Vec<LinkSpan> {
    let b = line.as_bytes();
    let mut closes: Vec<Option<usize>> = vec![None; b.len()];
    let mut opens_text: Vec<Option<usize>> = vec![None; b.len()];
    let (mut parens, mut brackets) = (Vec::new(), Vec::new());
    for (k, &c) in b.iter().enumerate() {
        match c {
            b'(' => parens.push(k),
            b')' => {
                if let Some(p) = parens.pop() {
                    closes[p] = Some(k);
                }
            }
            b'[' => brackets.push(k),
            b']' => opens_text[k] = brackets.pop(),
            // A bare destination cannot hold whitespace.
            c if c.is_ascii_whitespace() => parens.clear(),
            _ => {}
        }
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i] != b']' || b[i + 1] != b'(' || code[i] {
            i += 1;
            continue;
        }
        let open = i + 1;
        let end = if b.get(open + 1) == Some(&b'<') {
            // `(<…>)`: no `<` inside, then `>` and `)`. Each such scan stops
            // at the next `<` or `>`, so together they read the line once.
            b[open + 2..]
                .iter()
                .position(|&c| c == b'>' || c == b'<')
                .map(|k| open + 2 + k)
                .filter(|&gt| b[gt] == b'>' && b.get(gt + 1) == Some(&b')'))
                .map(|gt| gt + 2)
        } else {
            closes[open].map(|close| close + 1)
        };
        match end {
            Some(end) => {
                out.push(LinkSpan {
                    text: opens_text[i].unwrap_or(i),
                    open,
                    end,
                });
                i = end;
            }
            None => i += 2,
        }
    }
    out
}

/// What keeps `$…$` from byte `i` to byte `j` (the two dollars) from being
/// math: its first literal byte — code span, link destination — outside the
/// destinations of links that lie in it WHOLE, text and all; `None` when
/// there is none, and it may be math. `$L[y](t)$` and
/// `$\mathcal{F}[f](\omega)$` are math notation; a `$` pair inside a link's
/// destination, or across its edge, is part of a path.
///
/// O(j − i): each literal byte's link is recorded ([`Literals::link_at`]).
/// Filtering the line's links for every candidate, then searching them for
/// every literal byte, was super-linear on the UI thread.
fn math_blocker(i: usize, j: usize, literal: &Literals) -> Option<usize> {
    (i..j).find(|&k| {
        step();
        literal.mask[k]
            && !literal.link_at[k]
                .is_some_and(|l| literal.links[l].text > i && literal.links[l].end <= j)
    })
}

/// A diagram's SVG readied for iced's `svg` widget: recolored for the theme
/// and given a logical pixel size (its intrinsic units are stripped so the
/// widget's `Fixed` bounds + `Contain` fit drive the on-screen size).
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedSvg {
    pub svg: String,
    pub width: f32,
    pub height: f32,
    /// How wide it is before it is held to the side panel's width: what a
    /// wider place shows it at (a walkthrough's step read in the bottom panel).
    pub full_width: f32,
}

/// Widest an SVG may render — fits the explanation side panel; wider
/// diagrams scale down (preserving aspect) to fit.
const MAX_W: f32 = 356.0;

/// Recolor and size a diagram's raw SVG for display. The raw one is
/// theme-independent — it keeps the renderer's slate palette — so one kept on
/// disk follows a light/dark switch.
pub fn prepare_svg(svg: &str) -> PreparedSvg {
    let colored = crate::ai::render::recolor_mermaid(&without_page(svg));
    let (mut width, mut height) = viewbox_wh(svg).unwrap_or((MAX_W, MAX_W * 0.6));
    // Scale down to fit the panel (preserving aspect); never scale up.
    let full_width = width.max(1.0);
    if width > MAX_W {
        height *= MAX_W / width;
        width = MAX_W;
    }
    PreparedSvg {
        svg: strip_root_attrs(&colored, &["width"]),
        width: width.max(1.0),
        height: height.max(1.0),
        full_width,
    }
}

/// `svg` without the page it is drawn on: a sheet of another colour under
/// it, where what it is shown on is its page.
fn without_page(svg: &str) -> std::borrow::Cow<'_, str> {
    let page = || {
        let start = svg.find('>')? + 1;
        let rest = svg.get(start..)?;
        let sheet = &rest[..rest.find("/>")? + 2];
        let is_page = sheet.starts_with("<rect ") && sheet.contains("fill=\"#FFFFFF\"");
        is_page.then_some((start, start + sheet.len()))
    };
    match page() {
        Some((start, end)) => format!("{}{}", &svg[..start], &svg[end..]).into(),
        None => svg.into(),
    }
}

/// Parse the 3rd/4th numbers of the root `viewBox` (its width and height).
fn viewbox_wh(svg: &str) -> Option<(f32, f32)> {
    let head = svg.get(..svg.find('>')?)?;
    let at = head.find("viewBox=\"")? + 9;
    let val = &head[at..at + head[at..].find('"')?];
    let nums: Vec<f32> = val
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    match nums.as_slice() {
        [_, _, w, h, ..] => Some((*w, *h)),
        _ => None,
    }
}

/// Remove the named attributes from the root element (its first `<…>` tag).
fn strip_root_attrs(svg: &str, names: &[&str]) -> String {
    let Some(gt) = svg.find('>') else {
        return svg.to_string();
    };
    let mut head = svg[..gt].to_string();
    for name in names {
        let needle = format!(" {name}=\"");
        while let Some(p) = head.find(&needle) {
            if let Some(q) = head[p + needle.len()..].find('"') {
                head.replace_range(p..p + needle.len() + q + 1, "");
            } else {
                break;
            }
        }
    }
    format!("{head}{}", &svg[gt..])
}

/// Split an LLM markdown string into ordered [`Segment`]s.
pub fn segment(md: &str) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut prose = Prose::default();
    let mut lines = md.lines();
    let mut outdent = Outdent::default();

    while let Some(line) = lines.next() {
        let line = outdent.line(line);
        let Some((ch, n, info)) = fence_open(line) else {
            prose.text.push_str(line);
            prose.text.push('\n');
            continue;
        };
        let indent = line.len() - line.trim_start_matches(' ').len();
        // A fenced block (``` or ~~~): mermaid becomes a diagram; anything
        // else a Code segment, highlighted natively at prepare time. Either
        // way its contents — which may hold `$` — are never scanned for math.
        // An unclosed fence runs to the end, as in CommonMark.
        let lang = fence_lang(info).to_string();
        let mut body = Vec::new();
        for l in lines.by_ref() {
            if fence_closes(l, ch, n) {
                break;
            }
            // A line of code begins as far in as its fence does.
            let spaces = l.len() - l.trim_start_matches(' ').len();
            body.push(&l[spaces.min(indent)..]);
        }
        let body = body.join("\n");
        if lang.eq_ignore_ascii_case("math") && !body.trim().is_empty() {
            // A formula on its own, as GitHub reads one fenced so: in the
            // prose, and in the list it may be nested in.
            prose.text.push('\n');
            prose.text.push_str(&line[..indent]);
            prose.formula(&body, false);
            prose.text.push_str("\n\n");
            continue;
        }
        flush_prose(&mut prose, &mut out);
        outdent.after(indent);
        if lang.eq_ignore_ascii_case("mermaid") {
            out.push(Segment::Mermaid(body));
        } else {
            out.push(Segment::Code { lang, code: body });
        }
    }
    flush_prose(&mut prose, &mut out);
    out
}

/// Where the lines after a block of code nested in a list are read from. The
/// block parts them from the item they go on with, and read on their own, as
/// far in as the item's words are, they were code themselves.
#[derive(Default)]
struct Outdent(Option<usize>);

impl Outdent {
    /// A block that stood `indent` in has ended.
    fn after(&mut self, indent: usize) {
        self.0 = (indent > 0).then_some(usize::MAX);
    }

    /// `line`, from where the lines since the block begin: the first as far
    /// in as it is, and each after it from there, until one begins before it.
    fn line<'a>(&mut self, line: &'a str) -> &'a str {
        let Some(from) = self.0 else {
            return line;
        };
        let words = line.trim_start_matches(' ');
        if words.is_empty() {
            return line;
        }
        let from = from.min(line.len() - words.len());
        self.0 = (from > 0).then_some(from);
        &line[from..]
    }
}

/// The mark of where an answer is being written, at its end.
pub const CARET: &str = "▍";

/// `tail`, the block an answer being written is in, as it can be drawn as far
/// as it goes: as it will look once it is whole, with the [`CARET`] at its
/// end. What has begun there and not ended — bold, code, a link — is ended,
/// and what can only be read whole is left out until it is: a formula, a
/// table's head, a mark with nothing after it. Drawn as it was typed, an
/// answer of mathematics was a page of TeX until each paragraph ended.
pub fn under_way(tail: &str) -> String {
    let mut tail = tail.trim_end();
    // The fence still open, if one is, and whether the last line closed one.
    let mut fence: Option<(usize, u8, usize, &str)> = None;
    let mut closed = false;
    let mut at = 0;
    for line in tail.split_inclusive('\n') {
        let text = line.trim_end_matches(['\n', '\r']);
        match fence {
            Some((_, ch, n, _)) => {
                closed = fence_closes(text, ch, n);
                if closed {
                    fence = None;
                }
            }
            None => {
                closed = false;
                fence = fence_open(text).map(|(ch, n, info)| (at, ch, n, fence_lang(info)));
            }
        }
        at += line.len();
    }
    if let Some((start, _, length, lang)) = fence {
        let (before, block) = tail.split_at(start);
        match block.split_once('\n') {
            // A formula half written is none.
            Some(_) if lang.eq_ignore_ascii_case("math") => tail = before.trim_end(),
            // Half a diagram is drawn by nothing: its source, till it ends.
            Some((open, body)) if lang.eq_ignore_ascii_case("mermaid") => {
                let marks = open.len() - open.trim_start().len() + length;
                return format!("{before}{}\n{body}{CARET}", &open[..marks]);
            }
            Some(_) => return format!("{tail}{CARET}"),
            // Its language is still being written.
            None => tail = before.trim_end(),
        }
    } else if closed {
        return format!("{tail}\n\n{CARET}");
    }
    if let Some(start) = half_a_formula(tail) {
        tail = tail[..start].trim_end();
    }
    // A table is one once the line under its head is there.
    let block = tail.rfind("\n\n").map_or(0, |n| n + 2);
    let rows: Vec<&str> = tail[block..].lines().map(str::trim).collect();
    if !rows.is_empty() && rows.iter().all(|row| row.starts_with('|')) {
        let ruled = |row: &str| {
            let cells = |row: &str| row.matches('|').count();
            row.chars().all(|c| "|-: ".contains(c)) && cells(row) >= cells(rows[0])
        };
        if !rows.get(1).is_some_and(|row| ruled(row)) {
            tail = tail[..block].trim_end();
        } else if rows[rows.len() - 1].ends_with('|') {
            // In the row to come, or the one whose first bar is there.
            let rows = tail.trim_end_matches(['|', ' ']);
            let begun = rows.ends_with('\n');
            return format!("{}\n{CARET}", if begun { rows.trim_end() } else { tail });
        }
    }
    // Marks alone are no words yet: a list's, a heading's, a rule's.
    let start = tail.rfind('\n').map_or(0, |n| n + 1);
    let marks = |c: char| c.is_ascii_digit() || "-*_#>+`~=.) ".contains(c);
    if tail[start..].chars().all(marks) {
        tail = tail[..start].trim_end();
    }
    let start = tail.rfind('\n').map_or(0, |n| n + 1);
    let (line, ends) = ended(&tail[start..]);
    format!("{}{line}{CARET}{ends}", &tail[..start])
}

/// An answer's markdown, `md`, as it is read aloud ([`say::Reader`]): each
/// formula in it marked as one, found as it is for the page, and its code and
/// diagrams left out, which are seen. Where it is not `whole`, as far as it
/// is sure to be read so once it is: a formula half written is none yet, and
/// the last thing in it may be none after all (`$5$` before a `0`). One an
/// answer was cut off in is never said.
pub fn to_say(md: &str, whole: bool) -> String {
    let parts = segment(settled(md, whole));
    let mut said = String::with_capacity(md.len());
    for (n, part) in parts.iter().enumerate() {
        let Segment::Markdown { text, .. } = part else {
            said.push_str("\n\n");
            continue;
        };
        let mut pieces = formula::parted(text);
        let ends = !whole && n + 1 == parts.len();
        if ends && pieces.last().is_some_and(|last| formula::is_in(last)) {
            pieces.pop();
        }
        for piece in pieces {
            match Formula::of_word(piece) {
                Some(formula) => said.push_str(&say::formula(&formula.tex)),
                None => said.push_str(piece),
            }
        }
    }
    said
}

/// `md`, still being written, up to a formula that has begun in it and not
/// ended. Where it is `whole`, only one that is nothing else: `$HOME` is a
/// name.
fn settled(md: &str, whole: bool) -> &str {
    // Past its blocks of code; one of them may be a formula ([`segment`]).
    let mut fence: Option<(usize, u8, usize, &str)> = None;
    let (mut from, mut at) = (0, 0);
    for line in md.split_inclusive('\n') {
        let text = line.trim_end_matches(['\n', '\r']);
        let start = at;
        at += line.len();
        match fence {
            Some((_, ch, n, _)) if fence_closes(text, ch, n) => (fence, from) = (None, at),
            Some(_) => {}
            None => {
                fence = fence_open(text).map(|(ch, n, info)| (start, ch, n, fence_lang(info)));
            }
        }
    }
    let half = match fence {
        Some((start, .., lang)) if lang.eq_ignore_ascii_case("math") => (!whole).then_some(start),
        Some(_) => None,
        None => half_a_formula(&md[from..]).map(|half| from + half),
    };
    let named = |half: usize| md[half..].starts_with('$') && !md[half..].contains(['\\', '^']);
    match half {
        Some(half) if !whole || !named(half) => &md[..half],
        _ => md,
    }
}

/// Whether `text`, begun by a dollar with no other after it, may yet be a
/// formula: a price goes on in words (`$20/month`), and a name in a shell is
/// longer than one before there is a sign in it.
fn may_be_tex(text: &str) -> bool {
    let digits = text.starts_with(|c: char| c.is_ascii_digit());
    if text.starts_with(char::is_whitespace) {
        return text.trim().is_empty() || formula::plainly_tex(text);
    }
    if digits {
        let words = text.trim_start_matches(|c: char| c.is_ascii_digit() || ".,/%".contains(c));
        let word = words.trim_start().chars().take(3);
        if word.filter(|c| c.is_alphabetic()).count() == 3 {
            return false;
        }
    }
    text.contains(['\\', '^', '_', '{', '=', '<', '>']) || !digits && text.chars().nth(24).is_none()
}

/// Where in `prose`, which is still being written, a formula begins that has
/// not ended, if one does.
fn half_a_formula(prose: &str) -> Option<usize> {
    let mask = code_mask(prose);
    let start = prose.rfind('\n').map_or(0, |n| n + 1);
    // What is in code that has not ended either is no formula.
    let code = (start..prose.len()).find(|&i| {
        let bytes = prose.as_bytes();
        bytes[i] == b'`' && !mask[i] && !escaped(bytes, i)
    });
    let prose = match code {
        // But for one in backticks itself, `$`a_1`$`.
        Some(at) if !prose[..at].ends_with('$') => &prose[..at],
        _ => prose,
    };
    let bytes = prose.as_bytes();
    // On lines of its own; and how far those that are whole go.
    let (mut dollars, mut bracket, mut whole) = (None, None, 0);
    let mut i = 0;
    while i + 1 < bytes.len() {
        if is_dollar(prose, &mask, i) && is_dollar(prose, &mask, i + 1) {
            dollars = dollars.xor(Some(i));
            i += 2;
            whole = i;
            continue;
        }
        if bytes[i] == b'\\' && !mask[i] && !escaped(bytes, i) {
            let begins = || {
                let line = prose[..i].rfind('\n').map_or(0, |n| n + 1);
                formula::may_begin(&prose[line..i])
            };
            // An environment, or what may yet be the name of one.
            let rest = &prose[i..];
            let half = || match rest.strip_prefix("\\begin{") {
                Some(name) => !name.contains('}'),
                None => "\\begin{".starts_with(rest),
            };
            if dollars.is_none() && bracket.is_none() && bytes[i + 1] == b'b' && begins() {
                match formula::environment(rest) {
                    Some(long) => {
                        i += long;
                        whole = i;
                        continue;
                    }
                    None if formula::begins_environment(rest) || half() => return Some(i),
                    None => {}
                }
            }
            match bytes[i + 1] {
                b'[' if bracket.is_none() && begins() => bracket = Some(i),
                b']' if bracket.take().is_some() => whole = i + 2,
                _ => {}
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    if let Some(start) = dollars.or(bracket) {
        return Some(start);
    }
    // In the line being written, past those that are whole: where no other
    // dollar has followed one, or a bracket of LaTeX's has not been closed.
    let start = start.max(whole);
    let InDollars { formulas, open } = between_dollars(&prose[start..]);
    let mut open = open.into_iter().map(|at| start + at);
    let dollar = open.find(|&at| may_be_tex(&prose[at + 1..]));
    let rest = start + formulas.last().map_or(0, |last| last.end);
    let last_close = prose.rfind("\\)");
    let bracket = (rest..prose.len()).find(|&i| {
        let opens = match bytes.get(i + 1) {
            Some(b'(') => last_close.is_none_or(|close| close < i),
            next => next.is_none(),
        };
        bytes[i] == b'\\' && opens && !mask[i] && !escaped(bytes, i)
    });
    dollar.into_iter().chain(bracket).min()
}

/// `line`, the one being written, as far as it can be drawn, and the marks
/// that end what has begun in it and not ended.
fn ended(line: &str) -> (Cow<'_, str>, String) {
    let bytes = line.as_bytes();
    let mut code = vec![false; bytes.len()];
    for (start, end) in code_spans(line) {
        code[start..end].fill(true);
    }
    let in_code = |i: usize| code[i];
    let mut ends = String::new();
    let mut line = line;
    // Code, where a run of backticks has no partner.
    let open = (0..bytes.len()).find(|&i| bytes[i] == b'`' && !in_code(i) && !escaped(bytes, i));
    let words = open.unwrap_or(line.len());
    if let Some(start) = open {
        let run = line[start..].len() - line[start..].trim_start_matches('`').len();
        match line.len() == start + run {
            true => line = &line[..start],
            false => ends.push_str(&line[start..start + run]),
        }
    }
    // Bold, where its marks before the code are odd in number.
    let mut bold = None;
    let mut i = 0;
    while i + 1 < words {
        if bytes[i] == b'*' && bytes[i + 1] == b'*' && !in_code(i) && !escaped(bytes, i) {
            bold = bold.xor(Some(i));
            i += 2;
        } else {
            i += 1;
        }
    }
    if let Some(start) = bold {
        match line.len() == start + 2 {
            true => line = &line[..start],
            false => ends.push_str("**"),
        }
    }
    // A link whose address is still being written: its words.
    if open.is_none()
        && let Some(close) = line.rfind("](").filter(|&i| !in_code(i))
        && !line[close..].contains(')')
        && let Some(open) = line[..close].rfind('[')
    {
        let words = [&line[..open], &line[open + 1..close]].concat();
        return (words.into(), ends);
    }
    (line.trim_end().into(), ends)
}

/// The language of a fence's info string: its first word (`rust` of
/// `rust,ignore` or `python title="x.py"`).
fn fence_lang(info: &str) -> &str {
    info.split(|c: char| c.is_whitespace() || c == ',' || c == '{')
        .next()
        .unwrap_or("")
}

/// Markdown being written, its formulas read into it.
#[derive(Default)]
struct Prose {
    text: String,
    formulas: Vec<Formula>,
}

impl Prose {
    /// A formula, where it stands: the word that stands for it.
    fn formula(&mut self, tex: &str, inline: bool) {
        let formula = Formula::new(tex, inline);
        self.text.push_str(&formula.word());
        self.formulas.push(formula);
    }

    /// Words, the inline `$…$` math in their lines read into them.
    fn words(&mut self, text: &str) {
        for (n, line) in text.split('\n').enumerate() {
            if n > 0 {
                self.text.push('\n');
            }
            let Some(parts) = inline_math(line) else {
                self.text.push_str(line);
                continue;
            };
            for part in parts {
                match part {
                    Inline::Text(text) => self.text.push_str(text),
                    // In a table a bar is written `\\|`, where in TeX that is
                    // a double one.
                    Inline::Math(tex) if line.trim_start().starts_with('|') => {
                        self.formula(&tex.replace("\\|", "|"), true);
                    }
                    Inline::Math(tex) => self.formula(tex, true),
                }
            }
        }
    }
}

/// What stands before a place in its line, the places asked for in order:
/// the text between two of them is read once, however long its lines.
struct Line<'a> {
    text: &'a str,
    start: usize,
    read: usize,
}

impl<'a> Line<'a> {
    fn of(text: &'a str) -> Self {
        Line {
            text,
            start: 0,
            read: 0,
        }
    }

    fn before(&mut self, at: usize) -> &'a str {
        if let Some(n) = self.text[self.read..at].rfind('\n') {
            self.start = self.read + n + 1;
        }
        self.read = at;
        &self.text[self.start..at]
    }
}

/// Add an accumulated prose run to `out` as markdown, its math read into it
/// beside what is in it already.
fn flush_prose(run: &mut Prose, out: &mut Vec<Segment>) {
    let text = std::mem::take(run).text;
    if text.trim().is_empty() {
        return;
    }
    // Those read already, and those of a text made here, which has them so.
    let mut formulas = formula::all_in(&text);
    let run = bracketed(&text, &mut formulas, &mut Moved::default());
    let text = in_dollars(&run, &mut formulas);
    out.push(Segment::Markdown {
        text: text.trim_end().to_string(),
        formulas,
    });
}

/// `run` with the math between dollars read into it, and added to `formulas`:
/// on its own (`$$…$$`, possibly multi-line) and in a line (`$…$`). Code
/// spans are opaque to both.
pub(crate) fn in_dollars(run: &str, formulas: &mut Vec<Formula>) -> String {
    let mut prose = Prose {
        text: String::with_capacity(run.len()),
        formulas: std::mem::take(formulas),
    };
    let mut line = Line::of(run);
    // Split out display math first, so the inline scan never meets `$$`.
    let mask = code_mask(run);
    let open = |i: usize| is_dollar(run, &mask, i) && is_dollar(run, &mask, i + 1);
    let mut i = 0;
    let mut last = 0;
    while i + 1 < run.len() {
        if open(i)
            && let Some(end) = (i + 2..run.len().saturating_sub(1)).find(|&j| open(j))
            && !run[i + 2..end].trim().is_empty()
        {
            prose.words(&run[last..i]);
            let before = line.before(i);
            let tex = &run[i + 2..end];
            i = end + 2;
            // In a table's row there is no line for it to have to itself.
            if before.trim_start().starts_with('|') && !tex.contains('\n') {
                prose.formula(tex, true);
            } else {
                let (tex, long) = formula::with_stops(&unquoted(tex, before), &run[i..]);
                prose.formula(&tex, false);
                i += long;
            }
            last = i;
            continue;
        }
        i += 1;
    }
    prose.words(&run[last..]);
    *formulas = prose.formulas;
    prose.text
}

/// `md`, a file, with the math between LaTeX's own brackets read into it, if
/// it is written so ([`bracketed`]): a line that is `\[` and no more says it
/// is, as in an answer kept in a file. In any other file `\(…\)` is round
/// brackets, escaped, as GitHub reads it. With it, where each byte of it was.
pub(crate) fn brackets_read<'a>(md: &'a str, formulas: &mut Vec<Formula>) -> (Cow<'a, str>, Moved) {
    let mut moved = Moved::default();
    if !md.contains("\\[") {
        return (md.into(), moved);
    }
    // Its runs of words, and its blocks of code.
    let mut runs: Vec<(&str, bool)> = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let (mut from, mut at) = (0, 0);
    let mut written_so = false;
    for line in md.split_inclusive('\n') {
        let text = line.trim_end_matches(['\n', '\r']);
        let start = at;
        at += line.len();
        match fence {
            Some((ch, n)) if fence_closes(text, ch, n) => {
                runs.push((&md[from..at], true));
                (fence, from) = (None, at);
            }
            Some(_) => {}
            None => match fence_open(text) {
                Some((ch, n, _)) => {
                    runs.push((&md[from..start], false));
                    (fence, from) = (Some((ch, n)), start);
                }
                None => {
                    let opens = text.trim_end().strip_suffix("\\[");
                    written_so |= opens.is_some_and(formula::may_begin);
                }
            },
        }
    }
    runs.push((&md[from..], fence.is_some()));
    if !written_so {
        return (md.into(), moved);
    }
    let mut out = String::with_capacity(md.len());
    let mut from = 0;
    for (run, code) in runs {
        let mut in_run = Moved::default();
        let read = match code {
            true => run.into(),
            false => bracketed(run, formulas, &mut in_run),
        };
        moved.0.push((out.len(), from));
        let of_run = in_run
            .0
            .into_iter()
            .map(|(now, was)| (out.len() + now, from + was));
        moved.0.extend(of_run);
        out.push_str(&read);
        from += run.len();
    }
    (out.into(), moved)
}

/// Where the parts of a text stood in the one it was made of: each from a
/// byte of it on, with the byte that was it.
#[derive(Debug, Default)]
pub(crate) struct Moved(Vec<(usize, usize)>);

impl Moved {
    /// Where byte `at` of the text was.
    pub(crate) fn was(&self, at: usize) -> usize {
        let after = self.0.partition_point(|(now, _)| *now <= at);
        match after.checked_sub(1).map(|i| self.0[i]) {
            Some((now, was)) => was + (at - now),
            None => at,
        }
    }
}

/// `tex`, which opens in a line after `before`, without the quote marks its
/// later lines begin with where that line is in a quote: they are the
/// quote's, not a sign in the formula.
pub(crate) fn unquoted<'a>(tex: &'a str, before: &str) -> Cow<'a, str> {
    let marks = before
        .chars()
        .take_while(|c| c.is_whitespace() || *c == '>');
    let deep = marks.filter(|c| *c == '>').count();
    if deep == 0 || !tex.contains('\n') {
        return tex.into();
    }
    let mut lines = tex.split('\n');
    let mut out = lines.next().unwrap_or("").to_string();
    for line in lines {
        let mut line = line.trim_start();
        for _ in 0..deep {
            line = line.strip_prefix('>').unwrap_or(line).trim_start();
        }
        out.push('\n');
        out.push_str(line);
    }
    out.into()
}

/// `run` with the math between LaTeX's own brackets read into it, as `$…$`
/// is, and added to `formulas`: `\(…\)` in a line, `\[…\]` on lines of its
/// own, and an environment that holds nothing else (`\begin{align}`). Models
/// and notebooks write them all, and markdown takes their backslashes for
/// escapes: a formula was its TeX in round brackets.
///
/// `\[` opens one only where it begins a line (a list's or a quote's marks
/// before it) and `\]` closes it only where it ends one: in a sentence, as
/// in `\[optional\]`, they are brackets escaped. So with an environment; and
/// what stands between dollars is theirs.
///
/// Linear in the run: an opener that nothing closes is the last of its kind
/// looked for, in its line or in the run.
fn bracketed<'a>(run: &'a str, formulas: &mut Vec<Formula>, moved: &mut Moved) -> Cow<'a, str> {
    if !["\\(", "\\[", "\\begin{"]
        .iter()
        .any(|open| run.contains(open))
    {
        return run.into();
    }
    let mask = code_mask(run);
    let bytes = run.as_bytes();
    let is = |at: usize, bracket: u8| {
        bytes[at] == b'\\'
            && bytes.get(at + 1) == Some(&bracket)
            && !mask[at]
            && !escaped(bytes, at)
    };
    let dollars = |at: usize| is_dollar(run, &mask, at) && is_dollar(run, &mask, at + 1);
    let mut line = Line::of(run);
    let mut out = String::with_capacity(run.len());
    // How far `out` is of `run`, and a formula put in the place of what is
    // from `at` to `end` there.
    let mut last = 0;
    let mut put = |tex: &str, inline: bool, at: usize, end: usize| {
        let (tex, long) = match inline {
            true => (tex.to_string(), 0),
            false => formula::with_stops(tex, &run[end..]),
        };
        let formula = Formula::new(&tex, inline);
        out.push_str(&run[last..at]);
        out.push_str(&formula.word());
        formulas.push(formula);
        last = end + long;
        moved.0.push((out.len(), last));
    };
    // Where no bracket closes a line's math any more, and the run's.
    let (mut none_before, mut none_at_all, mut no_environment) = (0, false, false);
    let mut i = 0;
    while i < run.len() {
        if dollars(i) {
            let close = (i + 2..run.len()).find(|&j| dollars(j));
            i = close.unwrap_or(i) + 2;
            continue;
        }
        let inline = is(i, b'(') && i >= none_before;
        let display = !inline && is(i, b'[') && !none_at_all;
        let environment = is(i, b'b') && !no_environment && formula::begins_environment(&run[i..]);
        if !inline && !display && !environment {
            i += 1;
            continue;
        }
        let before = line.before(i);
        if !inline && !formula::may_begin(before) {
            i += 2;
            continue;
        }
        if environment {
            let Some(end) = formula::environment(&run[i..]).map(|long| i + long) else {
                no_environment = true;
                continue;
            };
            if formula::ends_line(&run[end..]) {
                put(&unquoted(&run[i..end], before), false, i, end);
            }
            i = end;
            continue;
        }
        let to = match inline {
            true => run[i..].find('\n').map_or(run.len(), |n| i + n),
            false => run.len(),
        };
        let close = if inline { b')' } else { b']' };
        let Some(end) = (i + 2..to).find(|&j| is(j, close)) else {
            if inline {
                none_before = to;
            } else {
                none_at_all = true;
            }
            i += 2;
            continue;
        };
        let tex = &run[i + 2..end];
        if !tex.trim().is_empty() && (inline || formula::ends_line(&run[end + 2..])) {
            put(&unquoted(tex, before), inline, i, end + 2);
        }
        i = end + 2;
    }
    out.push_str(&run[last..]);
    out.into()
}

/// Whether byte `i` of `text` is a live `$`: not inside a code span and not
/// backslash-escaped.
fn is_dollar(text: &str, mask: &[bool], i: usize) -> bool {
    text.as_bytes().get(i) == Some(&b'$') && !mask[i] && !escaped(text.as_bytes(), i)
}

/// What single dollars make of a line ([`between_dollars`]).
#[derive(Default)]
struct InDollars {
    /// The formulas, each from its opening dollar to past its closing one.
    formulas: Vec<Range<usize>>,
    /// The dollars no other has followed: where the line is still being
    /// written a formula may begin there.
    open: Vec<usize>,
}

/// A dollar of a line, and the next one in the same braces and the same run.
struct Dollar {
    at: usize,
    next: Option<usize>,
    /// Its braces are closed, and no other will follow it in them.
    closed: bool,
    /// Where the link's words begin that it is in, if it is in some; and which
    /// run of dollars it is of, those in the same link's words or in none.
    link: Option<usize>,
    run: usize,
}

/// The formulas in `line` between single dollars, as Pandoc reads them. The
/// first dollar after one ends a formula or there is none: with a space
/// before it, or where it is the next price's or variable's
/// ([`formula::may_end`]), the first began nothing, and this one may. So in
/// `$5 and $x$` there are a price and a formula, where looked for past it the
/// end made one of the two. `$PATH`, `$(…)` and `$5/$10` are text, and `\$`
/// never delimits.
///
/// A dollar in braces ends none that began outside them (`$\text{if $x$}$`),
/// nor does one in a link's words; past those, what began before them is
/// over. One in code or in a link's address is none, nor may a formula hold a
/// piece of either ([`math_blocker`]).
///
/// Linear in the line, which is model output on the UI thread: each dollar is
/// asked about once, with the one after it, and what no formula may hold is
/// resumed after, not met again from the next dollar.
fn between_dollars(line: &str) -> InDollars {
    let literal = literal_regions(line);
    let bytes = line.as_bytes();
    // Where a link's words begin, and where they end.
    let mut begins = vec![false; line.len() + 1];
    let mut ends = begins.clone();
    for link in &literal.links {
        (begins[link.text], ends[link.open]) = (true, true);
    }
    let mut dollars: Vec<Dollar> = Vec::new();
    // The last dollar in each of the braces open so far, and the links whose
    // words are being read.
    let mut braces: Vec<Option<usize>> = vec![None];
    let mut links = Vec::new();
    let mut run = 0;
    for (at, &mark) in bytes.iter().enumerate() {
        if ends[at] {
            links.pop();
        }
        if begins[at] {
            links.push(at);
        }
        if !b"{}$".contains(&mark) || literal.mask[at] || escaped(bytes, at) {
            continue;
        }
        match mark {
            b'{' => braces.push(None),
            b'}' if braces.len() > 1 => {
                if let Some(last) = braces.pop().flatten() {
                    dollars[last].closed = true;
                }
            }
            b'$' => {
                let this = dollars.len();
                let link = links.last().copied();
                if dollars.last().is_some_and(|last| last.link != link) {
                    run += 1;
                }
                if let Some(before) = braces.last_mut().and_then(|last| last.replace(this))
                    && dollars[before].run == run
                {
                    dollars[before].next = Some(this);
                }
                dollars.push(Dollar {
                    at,
                    next: None,
                    closed: false,
                    link,
                    run,
                });
            }
            _ => {}
        }
    }
    let mut found = InDollars::default();
    let mut this = 0;
    while let Some(dollar) = dollars.get(this) {
        step();
        this += 1;
        let at = dollar.at;
        if formula::is_a_prices(&line[..at], &line[at + 1..]) {
            continue;
        }
        let Some(next) = dollar.next else {
            if !dollar.closed && dollar.run == run {
                found.open.push(at);
            }
            continue;
        };
        let end = dollars[next].at;
        let tex = &line[at + 1..end];
        let formula = match tex.starts_with(char::is_whitespace) {
            true => tex.ends_with(char::is_whitespace) && formula::plainly_tex(tex),
            false => formula::may_end(tex, &line[end + 1..]),
        };
        if !formula {
            continue;
        }
        if quoted(tex).is_none()
            && let Some(blocker) = math_blocker(at, end, &literal)
        {
            while dollars.get(this).is_some_and(|next| next.at <= blocker) {
                this += 1;
            }
            continue;
        }
        found.formulas.push(at..end + 1);
        this = next + 1;
    }
    found
}

/// TeX in backticks just inside its dollars, as GitHub has it written where
/// markdown would read it: what is in them. They are no code of the line's.
fn quoted(tex: &str) -> Option<&str> {
    let tex = tex.strip_prefix('`')?.strip_suffix('`')?;
    (!tex.trim().is_empty() && !tex.contains('`')).then_some(tex)
}

/// `line` in pieces, its words and the formulas between single dollars in
/// them ([`between_dollars`]): `None` where there is no formula.
fn inline_math(line: &str) -> Option<Vec<Inline<'_>>> {
    let formulas = between_dollars(line).formulas;
    if formulas.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    let mut last = 0;
    for Range { start, end } in formulas {
        if last < start {
            parts.push(Inline::Text(&line[last..start]));
        }
        let tex = &line[start + 1..end - 1];
        parts.push(Inline::Math(quoted(tex).unwrap_or(tex)));
        last = end;
    }
    if last < line.len() {
        parts.push(Inline::Text(&line[last..]));
    }
    Some(parts)
}

/// Whether the byte at `i` is backslash-escaped (an odd run of backslashes
/// right before it).
fn escaped(bytes: &[u8], i: usize) -> bool {
    bytes[..i].iter().rev().take_while(|&&b| b == b'\\').count() % 2 == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Math that holds a whole link-shaped construct is math: `F[f](ω)` and
    /// `L[y](t)` are notation, and masking every `](…)` as a destination
    /// sent those lines to the markdown parser, which drew a link. A `$`
    /// pair inside a destination, or across its edge, is still a path.
    #[test]
    fn math_may_hold_a_whole_link_shaped_construct() {
        fn maths(line: &str) -> Vec<&str> {
            inline_math(line)
                .unwrap_or_default()
                .into_iter()
                .filter_map(|p| match p {
                    Inline::Math(m) => Some(m),
                    _ => None,
                })
                .collect()
        }
        assert_eq!(
            maths("The transform $\\mathcal{F}[f](\\omega)$ here."),
            ["\\mathcal{F}[f](\\omega)"]
        );
        assert_eq!(maths("Solve $L[y](t) = 0$."), ["L[y](t) = 0"]);
        assert!(maths("Open [it](src/$lang.$slug.tsx) now.").is_empty());
        assert!(
            maths("A $x [t](a$b) edge.").is_empty(),
            "across a destination's edge"
        );
        assert_eq!(maths("See [t](a$b) and $c$."), ["c"]);
        // In a link's words it is one, unless it goes on past them.
        assert_eq!(
            maths("[On $x$](src/a.rs) and [$y$, $z$](b.rs), then $w$."),
            ["x", "y", "z", "w"]
        );
        assert_eq!(maths("$a [b $c$ d](e) f$"), ["c"]);
        assert_eq!(maths("For [$5](a.md) or $6 [or $x](b.md) y$"), [""; 0]);
        // In backticks inside its dollars it is none of the line's code.
        assert_eq!(maths("So $`a_1 * b_2`$, not `$c$`."), ["a_1 * b_2"]);
    }

    /// Lines of words, prices, names and formulas, and the formulas there are
    /// in each.
    const LINES: [(&str, &[&str]); 25] = [
        ("It costs $5 and $x$ is the rest.", &["x"]),
        ("Between $5 and $10, take $x$ and $y$.", &["x", "y"]),
        ("It is $5/$10 a seat, for $x$ of them.", &["x"]),
        ("US$5 and $50% of $x$", &["x"]),
        ("$5 and $x_1$ in [it]($y$).", &["x_1"]),
        ("Merge it to v$MAJOR.$MINOR.x.", &[]),
        ("From $MAJOR.$MINOR.$PATCH on, $x$.", &["x"]),
        ("Set $HOME/$USER or $REPO:$TAG, then $x$.", &["x"]),
        ("${a}${b} and ${a}/${b}, $x$.", &["x"]),
        ("`$HOME` is $x$ and `$` is not.", &["x"]),
        ("- _$data_: see [$data](#data). Then $x$.", &["x"]),
        (
            "The $data keyword (see [$data reference](#d)), $x$.",
            &["x"],
        ),
        ("$a$ [b $c$ d](e) $f$", &["a", "c", "f"]),
        ("[It costs $5](a.md), not 6$. [Or $x$][b].", &["x"]),
        ("From 5$, or 6$/7$, to 8$: $x$.", &["x"]),
        ("It is $5 [for $x$](a.md), not 6$.", &["x"]),
        (
            "The $i$th, the $mn$th, $k$-means, $n$D.",
            &["i", "mn", "k", "n"],
        ),
        ("So $f($x$)$ it is, on $[$a, b$]$.", &["f(", ")", "[", "]"]),
        ("On $[0, 1)$, as in [it](a.md), $x$.", &["[0, 1)", "x"]),
        (
            "So $\\text{if $x$ is}$ and {$y$}.",
            &["\\text{if $x$ is}", "y"],
        ),
        ("cost is \\$5 and $x$", &["x"]),
        ("a$b$c, x$<$y and x$=$z", &["b", "<", "="]),
        ("$x $y$ and $z $", &["y"]),
        ("($x$) and $y$—$z$", &["x", "y", "z"]),
        ("其中$x$是，而$y$也是。", &["x", "y"]),
    ];

    /// A price or a variable begins no formula, nor takes the next one with
    /// it: looked for past the first dollar after it, the end of one was the
    /// next formula's, `$5 and $x$`. An answer and a file are read alike.
    #[test]
    fn a_price_or_a_variable_begins_no_formula() {
        for (line, found) in LINES {
            let segs = segment(line);
            let answer = maths(&segs);
            assert!(answer.iter().all(|(_, inline)| *inline), "{line}");
            let answer: Vec<&str> = answer.into_iter().map(|(tex, _)| tex).collect();
            assert_eq!(answer, found, "an answer: {line}");
            let doc = crate::editor::mddoc::parse(line, "a.md");
            let file: Vec<&str> = doc.math.iter().map(|math| math.tex.as_str()).collect();
            assert_eq!(file, found, "a file: {line}");
        }
        // In a table a name or a price is its own cell's, though the next
        // one's dollar is right against the bar.
        let table = "|a|b|\n|-|-|\n|$HOME|$PATH|\n|$5|$x$|\n|$|y|$|$z$|\n";
        let found = ["x", "|y|", "z"].map(|tex| (tex, true));
        assert_eq!(maths(&segment(table)), found);
    }

    /// A formula in a link's words, or in bold, is in them still once iced's
    /// reader has read them, however it is written. One was a link itself
    /// once: the outer one was lost, and beside a Chinese letter the stars
    /// stayed stars.
    #[test]
    fn a_formula_is_in_the_link_and_the_bold_it_is_written_in() {
        for (line, link) in [
            ("[On $x$ here](a.md), $w$", "On $x$ here"),
            ("[On \\(x\\)](a.md), \\(w\\)", "On $x$"),
            ("[$$x$$](a.md), $$w$$", "$$x$$"),
            ("[$[0, 1]$, **$x$**](a.md)", "$[0, 1]$, $x$"),
        ] {
            let links = parsed_links(prose(&segment(line)));
            let words: String = links.iter().map(|(words, _)| words.as_str()).collect();
            assert_eq!(formula::as_written(&words), link, "{line}");
            assert!(links.iter().all(|(_, to)| to == "a.md"), "{links:?}");
        }
        for (line, bold) in [("所以**$x$**是", "$x$"), ("设**$x$为$y$**。", "$x$为$y$")] {
            let items: Vec<_> = iced::widget::markdown::parse(prose(&segment(line))).collect();
            let [iced::widget::markdown::Item::Paragraph(text)] = items.as_slice() else {
                panic!("{items:?}");
            };
            let spans = text.spans(crate::theme::markdown_settings().style);
            let words: Vec<_> = spans.iter().map(|span| &*span.text).collect();
            assert_eq!(words.len(), 3, "{words:?}");
            assert_eq!(formula::as_written(words[1]), bold);
            let weight = spans[1].font.expect("a face").weight;
            assert_eq!(weight, iced::font::Weight::Bold);
        }
    }

    /// With spaces just inside its dollars a formula is one in an answer and
    /// in a notebook, if it can be nothing else.
    #[test]
    fn a_formula_may_have_spaces_inside_its_dollars() {
        let segs = segment("Where $ \\theta $ is, $ x $ too, and $ z^{[1](i)} = 0 $.");
        let found = ["\\theta", "x", "z^{[1](i)} = 0"].map(|tex| (tex, true));
        assert_eq!(maths(&segs), found);
        for words in [
            "It costs $ 5 and $ 10, or $ 5 - $ 10.",
            "Run $ cargo test and $ ls -a = b",
            "The $ or the $ sign, $ x$ and $x $.",
        ] {
            assert_eq!(maths(&segment(words)), [], "{words}");
        }
    }

    /// The math scan is linear in the line. Finding link destinations, code
    /// spans, each opener's closing `$`, and whether a span may be math each
    /// once searched the rest of the line from every candidate — quadratic,
    /// on the UI thread, over text a model wrote. Bounded in counted steps
    /// (`STEPS`), which no machine's speed can blur, with a timing kept as
    /// the backstop for work the count does not see.
    #[test]
    fn the_math_scan_is_linear_in_the_line() {
        // What is being written is read at every word of it.
        let started = std::time::Instant::now();
        for line in ["$5 ", "\\(x ", "`a` ", "**a ", "$a ", "[a]("] {
            let _ = under_way(&line.repeat(20_000));
        }
        let taken = started.elapsed();
        assert!(taken < std::time::Duration::from_secs(2), "{taken:?}");
        let started = std::time::Instant::now();
        for line in [
            // A run of `](` with no `)`: each looked for one to the end.
            "](".repeat(40_000),
            // The last of them ends at the last `$`, and meets the code
            // before it past a thousand links it may hold.
            "$x ".repeat(1_000) + &"[a](b)".repeat(1_000) + "`c` y$",
            // Nothing closes: each opener looked for a closer to the end.
            "$a ".repeat(20_000),
            // Escaped runs, none with a partner: each looked to the end.
            "\\``".repeat(20_000),
            // Brackets of LaTeX's that nothing closes, in a line and not.
            "\\(x ".repeat(20_000),
            "\\[x ".repeat(20_000),
            // Braces in braces, each with a pair of dollars the next is in:
            // round code, or with a space before the second.
            "${".repeat(10_000) + "`c`" + &"}$".repeat(10_000),
            "${".repeat(10_000) + &"} $".repeat(10_000),
            "$ {".repeat(10_000) + &"} $".repeat(10_000),
            // Links in the words of links, a dollar in each.
            "[$".repeat(10_000) + &"](a)".repeat(10_000),
        ] {
            STEPS.set(0);
            let segs = segment(&line);
            let steps = STEPS.get();
            assert!(
                segs.iter().all(|s| s.formulas().is_empty()),
                "math in {:?}…",
                &line[..12]
            );
            assert!(
                steps <= 4 * line.len(),
                "{steps} steps for {:?}… ({} bytes)",
                &line[..12],
                line.len()
            );
        }
        let code = vec![false; 80_000];
        assert!(link_destinations(&"](".repeat(40_000), &code).is_empty());
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
    }

    /// The display-math scan reads a whole prose run's mask and nothing else:
    /// it also built the per-byte link table the inline scan uses — sixteen
    /// bytes per byte of prose — and threw it away. Only the inline scan
    /// builds one, a line at a time; the mask is the same either way.
    #[test]
    fn the_display_math_scan_builds_no_link_table() {
        let line = "See [a](x/$y$.md), `$z$` and [b](<c $d$>) for $x$.";
        let prose = format!("{line}\n").repeat(200);
        LINK_TABLE_BYTES.set(0);
        let mask = code_mask(&prose);
        assert_eq!(
            LINK_TABLE_BYTES.get(),
            0,
            "a link table for the whole prose"
        );
        assert_eq!(mask, literal_regions(&prose).mask);
        assert!(mask.iter().any(|&m| m) && !mask.iter().all(|&m| m));

        LINK_TABLE_BYTES.set(0);
        let _ = segment(&prose);
        assert_eq!(
            LINK_TABLE_BYTES.get(),
            200 * line.len(),
            "the inline scan's tables are the lines' alone"
        );
    }

    /// A15: a link destination is a path, not prose: a cited route file named
    /// `$lang.$slug.tsx` — linkified or written as a plain link — stays one
    /// markdown link instead of having `$lang.$` read as math, while real
    /// math on the same line is still math.
    #[test]
    fn dollars_in_a_link_destination_are_not_math() {
        let cited = linkify_citations("See `src/routes/$lang.$slug.tsx:3` and $x^2$.", |p| {
            (p == "src/routes/$lang.$slug.tsx").then(|| p.to_string())
        });
        assert!(
            cited.contains("](<clew:src/routes/$lang.$slug.tsx:3>)"),
            "{cited}"
        );
        let segs = segment(&cited);
        assert_eq!(maths(&segs), [("x^2", true)], "{segs:?}");
        assert!(
            prose(&segs).contains("](<clew:src/routes/$lang.$slug.tsx:3>)"),
            "the link was split: {segs:?}"
        );
        // A plain link, and one whose destination has balanced parentheses.
        for md in [
            "Open [the route](src/routes/$lang.$slug.tsx) now.",
            "Open [it](docs/a_(b)_$x.$y.md) now.",
        ] {
            let segs = segment(md);
            assert_eq!((maths(&segs), prose(&segs)), (vec![], md), "{md}");
        }
        // Brackets that open no destination leave the math alone.
        assert_eq!(maths(&segment("f[x] ($a$) and $b$")).len(), 2);
    }

    #[test]
    fn plain_markdown_is_one_segment() {
        let segs = segment("# Title\n\nA paragraph with `code`.");
        assert_eq!(segs.len(), 1);
        assert_eq!(prose(&segs), "# Title\n\nA paragraph with `code`.");
        assert!(maths(&segs).is_empty());
    }

    /// The markdown of `segs`, which are prose alone.
    fn prose(segs: &[Segment]) -> &str {
        match segs {
            [Segment::Markdown { text, .. }] => text,
            other => panic!("not one run of prose: {other:#?}"),
        }
    }

    /// The formulas in `segs`: each one's TeX, and whether it is in a line.
    fn maths(segs: &[Segment]) -> Vec<(&str, bool)> {
        segs.iter()
            .flat_map(Segment::formulas)
            .map(|formula| (formula.tex.as_str(), formula.inline))
            .collect()
    }

    /// A formula stays in its prose, as the word that stands for it, what is
    /// round it as it was: one on its own in a paragraph of its own, one in a
    /// line in its line, in its list and in its table.
    #[test]
    fn a_formula_stays_where_it_stands() {
        let word = |tex: &str, inline: bool| Formula::new(tex, inline).word();
        let segs = segment("Before.\n\n$$\\int_0^1 x\\,dx$$\n\nAfter.");
        assert_eq!(maths(&segs), [("\\int_0^1 x\\,dx", false)]);
        let integral = word("\\int_0^1 x\\,dx", false);
        assert_eq!(prose(&segs), format!("Before.\n\n{integral}\n\nAfter."));

        let segs = segment("1. First, $a$ **and $b$**.\n2. Then:\n   $$\n   c\n   + d\n   $$\n");
        assert_eq!(maths(&segs), [("a", true), ("b", true), ("c + d", false)]);
        let (a, b, c) = (word("a", true), word("b", true), word("c + d", false));
        assert_eq!(
            prose(&segs),
            format!("1. First, {a} **and {b}**.\n2. Then:\n   {c}")
        );

        // A row of a table has no line to give one that asks for its own; a
        // bar in a formula is no edge of its cell.
        let segs = segment("| a |\n| - |\n| $x | y$ |\n| $x \\| z$ |\n| $$z$$ |");
        assert_eq!(
            maths(&segs),
            [("x | y", true), ("x | z", true), ("z", true)]
        );
        assert_eq!(prose(&segs).matches('|').count(), 10);

        // The marks of a quote are no signs of the formula that spans them.
        let segs = segment("> So\n> $$\n> a\n> > b\n> $$\n");
        assert_eq!(maths(&segs), [("a > b", false)]);

        // Fenced as math it is one too, in the item it is nested in.
        let segs = segment("- Here:\n  ```math\n  x^2 $$\n  ```\n- There.");
        assert_eq!(maths(&segs), [("x^2 $$", false)]);
        let nested = format!("\n  {}\n", word("x^2 $$", false));
        assert!(prose(&segs).contains(&nested));
    }

    /// Code nested in a list begins where its fence does, and what goes on in
    /// the item after it is words, as far in as they stand: they were code,
    /// four spaces in.
    #[test]
    fn what_is_nested_in_a_list_reads_as_it_does_in_it() {
        let segs = segment(
            "1. Do this:\n\n    ```sh\n    npm i\n      --all\n    ```\n\n    Then look:\n\n\
             \x20   - at one\n        - and two\n\n2. Done.\n    Really.",
        );
        let [
            Segment::Markdown { text: first, .. },
            Segment::Code { lang, code },
            Segment::Markdown { text: rest, .. },
        ] = segs.as_slice()
        else {
            panic!("{segs:#?}");
        };
        assert_eq!(first, "1. Do this:");
        assert_eq!((lang.as_str(), code.as_str()), ("sh", "npm i\n  --all"));
        assert_eq!(
            rest.trim(),
            "Then look:\n\n- at one\n    - and two\n\n2. Done.\n    Really."
        );
        // Code at the margin leaves what follows it as it stands.
        let segs = segment("```\na\n```\n\n    b");
        assert_eq!(segs.len(), 2);
        assert!(matches!(&segs[1], Segment::Markdown { text, .. } if text.contains("    b")));
    }

    /// An answer's last block is drawn as far as it is written: what has begun
    /// in it is ended, and what can only be read whole waits until it is.
    #[test]
    fn a_block_being_written_is_drawn_as_it_will_look() {
        for (written, drawn) in [
            ("It reads the fi", "It reads the fi▍"),
            ("", "▍"),
            // Begun and not ended.
            ("**The typo", "**The typo▍**"),
            ("So **bold** and **", "So **bold** and▍"),
            ("See `src/ap", "See `src/ap▍`"),
            ("**See `src/ap", "**See `src/ap▍`**"),
            ("See `a`, `", "See `a`,▍"),
            ("See [the guide](https://exa", "See the guide▍"),
            ("A `**` in code", "A `**` in code▍"),
            // A formula waits until it is whole.
            ("Let $\\mathcal{F}_", "Let▍"),
            ("Let $x$ and $y", "Let $x$ and▍"),
            ("Let $x$ be", "Let $x$ be▍"),
            ("Let $", "Let▍"),
            ("Let \\(x + ", "Let▍"),
            ("Let \\(x\\) be", "Let \\(x\\) be▍"),
            ("So:\n$$\n\\int_0", "So:▍"),
            ("So:\n\\[\n\\int_0", "So:▍"),
            ("So:\n$$x$$", "So:\n$$x$$▍"),
            ("So:\n```math\nx^", "So:▍"),
            ("So $\\text{if $x$ is", "So▍"),
            ("So $`a_1", "So▍"),
            ("Let $ ", "Let▍"),
            ("Let $ \\theta", "Let▍"),
            ("So:\n- \\[ x", "So:▍"),
            ("So:\n\\begin{align}\na &= b \\\\\n", "So:▍"),
            ("So:\n\\begin{ali", "So:▍"),
            ("So:\n\\be", "So:▍"),
            (
                "\\begin{align}a\\end{align}\nand",
                "\\begin{align}a\\end{align}\nand▍",
            ),
            ("\\begin{itemize}\n\\item a", "\\begin{itemize}\n\\item a▍"),
            // A price, and a shell's name, are words.
            ("It costs $5 and", "It costs $5 and▍"),
            ("It costs $5 and $x_1", "It costs $5 and▍"),
            ("It is $20/month = ", "It is $20/month =▍"),
            ("It was 5$, and", "It was 5$, and▍"),
            ("For $5 [see $x$](a.md), or", "For $5 [see $x$](a.md), or▍"),
            ("Run $ cargo", "Run $ cargo▍"),
            ("Set `$HO", "Set `$HO▍`"),
            (
                "Set $PATH and the rest of the shell",
                "Set $PATH and the rest of the shell▍",
            ),
            // Marks with nothing after them are no words.
            ("Intro:\n\n-", "Intro:▍"),
            ("- One\n- Tw", "- One\n- Tw▍"),
            ("- One\n2", "- One▍"),
            ("##", "▍"),
            ("## Ho", "## Ho▍"),
            // A table, once the line under its head is there.
            ("| a | b |\n| - |", "▍"),
            ("So:\n\n| a | b |", "So:▍"),
            ("| a | b |\n| - | - |", "| a | b |\n| - | - |\n▍"),
            (
                "| a | b |\n| - | - |\n| 1 | 2",
                "| a | b |\n| - | - |\n| 1 | 2▍",
            ),
            (
                "| a | b |\n| - | - |\n| 1 | 2 |\n|",
                "| a | b |\n| - | - |\n| 1 | 2 |\n▍",
            ),
            // Code runs to where it is written, a diagram as its source, and
            // after a fence that closes the mark is on a line of its own.
            ("```rust\nfn ma", "```rust\nfn ma▍"),
            ("So:\n\n```ru", "So:▍"),
            ("```mermaid\ngraph TD\n A--", "```\ngraph TD\n A--▍"),
            (
                "- So:\n  ~~~~ mermaid wide\n  graph",
                "- So:\n  ~~~~\n  graph▍",
            ),
            ("```\na\n```\n", "```\na\n```\n\n▍"),
        ] {
            assert_eq!(under_way(written), drawn, "{written:?}");
        }
    }

    /// Nothing an answer is made of is drawn as its marks at any point of its
    /// being written: no half of a formula, no dollar, no stars.
    #[test]
    fn an_answer_is_never_drawn_as_its_marks() {
        let said = "**The \u{3c3}-algebra.** Let $\\le$ be an order on $T$, see `src/a.rs`.\n\
                    - $(\\Omega, \\mathcal{F})$ is **measurable**, so\n\
                    $$\n\\frac{a}{b}\n$$\n\
                    and [the rest](https://example.com) follows \\(x_1\\).";
        for end in (0..=said.len()).filter(|&end| said.is_char_boundary(end)) {
            let segs = segment(&under_way(&said[..end]));
            let shown = prose(&segs);
            for mark in ["$", "\\", "frac", "mathcal"] {
                assert!(!shown.contains(mark), "{mark} in {shown:?}");
            }
            let stars = shown.matches("**").count();
            assert!(stars.is_multiple_of(2), "half a bold in {shown:?}");
        }
    }

    /// LaTeX's own brackets, which models write as often as dollars, are math
    /// too: in a line, and on lines of their own. Brackets escaped in a
    /// sentence, in code, or that nothing closes, are as they were.
    #[test]
    fn math_in_brackets_is_math() {
        let segs = segment(
            "Let \\( x \\) and \\(y\\)2 be:\n\\[\n\\frac{x}{y}\n\\]\n\n\
             - \\[ z \\].\n\n> \\[\n> w\n> \\]",
        );
        assert_eq!(
            maths(&segs),
            [
                ("x", true),
                ("y", true),
                ("\\frac{x}{y}", false),
                ("z .", false),
                ("w", false)
            ]
        );
        assert!(!prose(&segs).contains('\\'), "{}", prose(&segs));
        for kept in [
            "Call it with \\[optional\\] arguments.",
            "\\[optional\\] arguments come last.",
            "In code, `\\(x\\)` is a pattern.",
            "An open \\( alone, and \\[ too.",
            "A path\\\\(x\\\\) escaped twice.",
            "Nothing in \\(\\) or \\( \\).",
        ] {
            let segs = segment(kept);
            assert_eq!((maths(&segs), prose(&segs)), (vec![], kept));
        }
    }

    /// An environment of LaTeX's that holds mathematics is a formula on its
    /// own with no dollars round it, as notebooks have them: in the words, in
    /// a list, in a quote. One between dollars is theirs; one of words, in
    /// code, in a sentence or that nothing ends is as it was.
    #[test]
    fn an_environment_is_a_formula_without_dollars() {
        let segs = segment(
            "So:\n\\begin{align*}\na &= b \\\\\n- c &= d\n\\end{align*}.\nThen\n\n\
             - \\begin{cases} 1 \\end{cases}\n\n\
             > \\begin{gather}\n> x\n> \\end{gather}\n\n\
             $$\n\\begin{aligned} y \\end{aligned}\n$$",
        );
        assert_eq!(
            maths(&segs),
            [
                ("\\begin{align*} a &= b \\\\ - c &= d .\\end{align*}", false),
                ("\\begin{cases} 1 \\end{cases}", false),
                ("\\begin{gather} x \\end{gather}", false),
                ("\\begin{aligned} y \\end{aligned}", false),
            ]
        );
        assert!(!prose(&segs).contains("begin"), "{}", prose(&segs));
        for kept in [
            "\\begin{itemize}\n\\item a\n\\end{itemize}",
            "Open it with \\begin{align} and \\end{align}",
            "`\\begin{align}a\\end{align}`",
            "\\begin{align} a &= b",
            "\\begin{align} a \\end{align} and on",
        ] {
            let segs = segment(kept);
            assert_eq!((maths(&segs), prose(&segs)), (vec![], kept));
        }
        // Nor is a long run of them that nothing ends read over and over.
        for open in ["\\begin{", "\\begin{align}\n"] {
            let began = std::time::Instant::now();
            let segs = segment(&open.repeat(40_000));
            assert_eq!(maths(&segs), []);
            assert!(began.elapsed().as_secs() < 20, "{open:?}");
        }
    }

    /// The comma after a formula on its own goes with it: the words after it
    /// began with one, or it was alone on a line.
    #[test]
    fn no_line_begins_with_the_comma_of_a_formula() {
        let segs = segment("So $$a$$, and $$b$$。\n\nOr\n\n\\[ c \\]，\n\nwhere $d$, $e$.");
        let set = |tex: &str, inline: bool| Formula::new(tex, inline).word();
        assert_eq!(
            prose(&segs),
            format!(
                "So {} and {}\n\nOr\n\n{}\n\nwhere {}, {}.",
                set("a,", false),
                set("b.", false),
                set("c ,", false),
                set("d", true),
                set("e", true),
            )
        );
    }

    /// A file that has `\[` on a line of its own writes its math in LaTeX's
    /// brackets, and it is read from them, but not in its code. In any other
    /// they are brackets, escaped.
    #[test]
    fn a_file_is_read_in_the_brackets_it_uses() {
        let read = |md: &str| {
            let mut formulas = Vec::new();
            let text = brackets_read(md, &mut formulas).0.into_owned();
            let formulas: Vec<String> = formulas.iter().map(Formula::written).collect();
            (text, formulas)
        };
        let code = "~~~tex\n\\[\n\\(z\\)\n\\]\n~~~\n";
        let (text, formulas) = read(&format!(
            "Let \\(x\\) be\n\n1. \\[\n   y\n   \\],\n\n{code}\nand `\\(w\\)`.\n"
        ));
        assert_eq!(formulas, ["$x$", "$$y ,$$"]);
        assert!(text.contains(code), "{text}");
        assert!(text.ends_with("and `\\(w\\)`.\n"), "{text}");
        for kept in [
            "Run irb \\(interactive Ruby\\).\n",
            "Call it \\[optional\\] with \\(x\\).\n\\[\\]\n",
            &format!("{code}\\(x\\)\n"),
            "~~~\n\\[\n\\(x\\)\n\\]\n",
        ] {
            assert_eq!(read(kept), (kept.to_string(), vec![]));
        }
    }

    #[test]
    fn mermaid_fence_becomes_a_diagram_and_other_fences_become_code() {
        let segs = segment("```mermaid\ngraph TD\n A-->B\n```\n\n```rust\nlet x = 1;\n```");
        assert!(
            segs.iter()
                .any(|s| matches!(s, Segment::Mermaid(b) if b.contains("A-->B")))
        );
        // The rust fence becomes a Code segment for native highlighting.
        assert!(segs.iter().any(
            |s| matches!(s, Segment::Code { lang, code } if lang == "rust" && code == "let x = 1;")
        ));
    }

    #[test]
    fn citations_linkify_only_real_project_files() {
        let resolve = |p: &str| matches!(p, "src/main.rs" | "Cargo.toml").then(|| p.to_string());
        let md = "Entry is `src/main.rs:62` ([[bin]] in `Cargo.toml`), not `Vec<String>`.\n\
                  ```rust\nlet a = `src/main.rs:1`;\n```";
        let out = linkify_citations(md, resolve);
        assert!(out.contains("[`src/main.rs:62`](<clew:src/main.rs:62>)"));
        assert!(out.contains("[`Cargo.toml`](<clew:Cargo.toml>)"));
        // Non-files keep their code-chip form; fenced code is untouched.
        assert!(out.contains("`Vec<String>`"));
        assert!(out.contains("let a = `src/main.rs:1`;"));
    }

    /// L11: a citation written in brackets where the code span was asked
    /// for — `[src/ui/toolbar.rs:90]` — is a link as well; a link, an
    /// image, a footnote, a TOML section and text that names no file are
    /// left as they are.
    #[test]
    fn citations_in_brackets_linkify_too() {
        let resolve =
            |p: &str| matches!(p, "src/ui/toolbar.rs" | "Cargo.toml").then(|| p.to_string());
        let out = linkify_citations(
            "Drawn at [src/ui/toolbar.rs:90], set in [Cargo.toml].",
            resolve,
        );
        assert_eq!(
            out,
            "Drawn at [`src/ui/toolbar.rs:90`](<clew:src/ui/toolbar.rs:90>), set in \
             [`Cargo.toml`](<clew:Cargo.toml>)."
        );
        for kept in [
            "[src/ui/toolbar.rs:90](https://example.com)",
            "![src/ui/toolbar.rs](img.png)",
            "[src/ui/toolbar.rs][ref]",
            "[^1] and [[bin]] in [no/such/file.rs:3]",
            "`[src/ui/toolbar.rs:90]` as code",
        ] {
            assert_eq!(linkify_citations(kept, resolve), kept);
        }
        // Both forms on one line, each linked once.
        let both = linkify_citations("`Cargo.toml` and [src/ui/toolbar.rs:9]", resolve);
        assert_eq!(
            both,
            "[`Cargo.toml`](<clew:Cargo.toml>) and \
             [`src/ui/toolbar.rs:9`](<clew:src/ui/toolbar.rs:9>)"
        );
    }

    #[test]
    fn citation_line_ranges_collapse_to_their_start() {
        let resolve = |p: &str| (p == "src/app/update.rs").then(|| p.to_string());
        let out = linkify_citations("see `src/app/update.rs:62-70`", resolve);
        assert!(out.contains("[`src/app/update.rs:62-70`](<clew:src/app/update.rs:62>)"));
    }

    #[test]
    fn bare_file_names_resolve_through_the_lookup() {
        // The caller resolves unique basenames to their rel.
        let resolve = |p: &str| (p == "theme.rs").then(|| "src/miscellaneous/theme.rs".to_string());
        let out = linkify_citations("palette in `theme.rs:37`", resolve);
        assert!(out.contains("[`theme.rs:37`](<clew:src/miscellaneous/theme.rs:37>)"));
    }

    /// The link text and destination of every link iced's markdown parser
    /// finds in `md`.
    fn parsed_links(md: &str) -> Vec<(String, String)> {
        use iced::widget::markdown::{Item, parse};
        let style = crate::theme::markdown_settings().style;
        let mut out = Vec::new();
        for item in parse(md).collect::<Vec<Item>>() {
            if let Item::Paragraph(text) = item {
                for span in text.spans(style).iter() {
                    if let Some(link) = &span.link {
                        out.push((span.text.to_string(), link.clone()));
                    }
                }
            }
        }
        out
    }

    /// `__init__.py` inside plain link text parsed as emphasis ("init.py" in
    /// bold); inside a code span it stays literal and monospaced. A path with
    /// a space stays one link whose destination is the path itself.
    #[test]
    fn citations_keep_their_code_span_and_survive_spaces() {
        let resolve =
            |p: &str| matches!(p, "pkg/__init__.py" | "docs/my notes.md").then(|| p.to_string());
        let out = linkify_citations("see `pkg/__init__.py` and `docs/my notes.md:3`\n", resolve);
        assert_eq!(
            out,
            "see [`pkg/__init__.py`](<clew:pkg/__init__.py>) and \
             [`docs/my notes.md:3`](<clew:docs/my notes.md:3>)\n"
        );
        assert_eq!(
            parsed_links(&out),
            [
                (
                    "pkg/__init__.py".to_string(),
                    "clew:pkg/__init__.py".to_string()
                ),
                (
                    "docs/my notes.md:3".to_string(),
                    "clew:docs/my notes.md:3".to_string()
                ),
            ]
        );
    }

    /// Fences of either kind and of any length are left alone, as are code
    /// spans that already are link text.
    #[test]
    fn citations_skip_tilde_fences_and_existing_links() {
        let resolve = |p: &str| (p == "a.rs").then(|| p.to_string());
        let md = "~~~\n`a.rs`\n~~~\n````\n```\n`a.rs`\n````\n[`a.rs`](https://x)\n`a.rs`";
        let out = linkify_citations(md, resolve);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[1], "`a.rs`", "inside ~~~");
        assert_eq!(
            lines[5], "`a.rs`",
            "inside a 4-backtick fence (``` does not close it)"
        );
        assert_eq!(lines[7], "[`a.rs`](https://x)", "already a link");
        assert_eq!(lines[8], "[`a.rs`](<clew:a.rs>)");
    }

    /// What iced's reader makes of prose with formulas in it: one paragraph
    /// of one, its words and its formulas in their order, and a list that
    /// keeps its numbers.
    #[test]
    fn a_line_with_formulas_is_one_paragraph() {
        use iced::widget::markdown::{Bullet, Item, parse};
        let style = crate::theme::markdown_settings().style;
        let read = |items: &[Item]| -> Vec<String> {
            let [Item::Paragraph(text)] = items else {
                panic!("not one paragraph: {items:#?}");
            };
            let spans = text.spans(style);
            let pieces = spans.iter().flat_map(|span| formula::parted(&span.text));
            pieces
                .map(|piece| formula::as_written(piece).into_owned())
                .collect()
        };
        let items = |md: &str| -> Vec<Item> { parse(prose(&segment(md))).collect() };
        assert_eq!(
            read(&items(
                "The ratio $E = mc^2$ must\nhold, **as $x$ does**, here."
            )),
            [
                "The ratio ",
                "$E = mc^2$",
                " must",
                " ",
                "hold, ",
                "as ",
                "$x$",
                " does",
                ", here."
            ]
        );
        let list = items("3. First $a$\n4. then $b$.");
        let [
            Item::List {
                start: Some(3),
                bullets,
            },
        ] = list.as_slice()
        else {
            panic!("not one numbered list: {list:#?}");
        };
        let said: Vec<Vec<String>> = bullets
            .iter()
            .map(|bullet| {
                let (Bullet::Point { items } | Bullet::Task { items, .. }) = bullet;
                read(items)
            })
            .collect();
        assert_eq!(said, [vec!["First ", "$a$"], vec!["then ", "$b$", "."]]);
    }

    #[test]
    fn dollars_in_code_fence_are_not_math() {
        let segs = segment("```sh\necho $HOME and $PATH\n```");
        assert!(renderables(&segs).is_empty() && maths(&segs).is_empty());
    }

    #[test]
    fn a_diagram_is_drawn_on_no_page_of_its_own() {
        let sheet = r##"<rect x="-5" y="-1" width="9" height="9" fill="#FFFFFF"/>"##;
        let part = r##"<rect x="0" y="0" width="2" height="2" fill="#F8FAFC"/>"##;
        let of = |inside: &str| format!(r#"<svg viewBox="0 0 9 9">{inside}</svg>"#);
        let both = of(&format!("{sheet}{part}"));
        assert_eq!(without_page(&both), of(part));
        assert_eq!(without_page(&of(part)), of(part));
    }

    #[test]
    fn prepare_svg_sizes_mermaid_from_viewbox_and_caps_width() {
        let raw = r#"<svg viewBox="-8 -8 285.6 216.8" width="100%" style="max-width:285.6px"><text>x</text></svg>"#;
        let p = prepare_svg(raw);
        assert!(
            !p.svg.contains("width=\"100%\""),
            "percentage width stripped"
        );
        assert!(
            (p.width - 285.6).abs() < 1.0,
            "under the cap → intrinsic width"
        );
        // Aspect preserved.
        assert!((p.height / p.width - 216.8 / 285.6).abs() < 0.01);
    }

    #[test]
    fn renderables_are_deduplicated_by_key() {
        let graph = "```mermaid\ngraph TD\n A-->B\n```\n";
        let segs = segment(&format!("{graph}\nand again\n\n{graph}"));
        let r = renderables(&segs);
        assert_eq!(r.len(), 1, "identical diagrams share one render: {r:?}");
        assert_eq!(r[0].src, "graph TD\n A-->B");
    }
}

/// Math detection (E1-6): Pandoc's `$` rules, code opacity, `~~~` fences, and
/// markdown kept around inline math.
#[cfg(test)]
mod math_tests {
    use super::*;

    fn has_math(segs: &[Segment]) -> bool {
        segs.iter().any(|s| !s.formulas().is_empty())
    }

    /// The one run of prose `segs` are, each formula in it as it was written.
    fn written(segs: &[Segment]) -> String {
        let [Segment::Markdown { text, formulas }] = segs else {
            panic!("not one run of prose: {segs:#?}");
        };
        let pieces = formula::parted(text).into_iter();
        let read: Vec<Formula> = pieces.filter_map(Formula::of_word).collect();
        assert_eq!(&read, formulas, "not all of them are noted");
        formula::as_written(text).into_owned()
    }

    /// Money, shell variables and jQuery are prose, and the paragraph stays
    /// ONE markdown segment — its bold and links intact.
    #[test]
    fn dollar_signs_in_prose_are_not_math() {
        for md in [
            "It costs $5 and **$10** with tax.",
            "Set $PATH and $HOME, then run `$(pwd)`.",
            "Upgrades are $5/$10 per [seat](clew:src/a.rs).",
            "jQuery's $('#id') and $.ajax both work.",
            "Escaped \\$x\\$ stays literal.",
            "A lone $ sign.",
            "Price $ 5 $ total.",
        ] {
            let segs = segment(md);
            assert!(!has_math(&segs), "false math in {md:?}: {segs:?}");
            assert!(renderables(&segs).is_empty());
            assert_eq!(written(&segs), md);
        }
    }

    /// Code is opaque: `$$` or `$…$` inside a code span (of any backtick
    /// length) or a fence of either kind is never math.
    #[test]
    fn code_is_opaque_to_math() {
        let segs = segment("Use `echo $$` for the PID and `$x$` literally.");
        assert!(!has_math(&segs), "{segs:?}");
        let line = "A span ``a $b$ ` c`` then $y$.";
        let segs = segment(line);
        assert_eq!(segs[0].formulas(), [Formula::new("y", true)]);
        assert_eq!(written(&segs), line);
        let segs = segment("~~~sh\necho $HOME $$ $x$\n~~~\n\n~~~mermaid\ngraph TD\n A-->B\n~~~");
        assert!(!has_math(&segs), "{segs:?}");
        assert!(segs.contains(&Segment::Code {
            lang: "sh".into(),
            code: "echo $HOME $$ $x$".into()
        }));
        assert!(
            segs.iter()
                .any(|s| matches!(s, Segment::Mermaid(b) if b.contains("A-->B")))
        );
        // A longer fence is only closed by one at least as long.
        let segs = segment("````md\n```rust\nlet x = \"$y$\";\n```\n````");
        assert_eq!(
            segs,
            vec![Segment::Code {
                lang: "md".into(),
                code: "```rust\nlet x = \"$y$\";\n```".into()
            }]
        );
    }

    /// Real math is still found: inline next to punctuation, and display
    /// math spanning lines.
    #[test]
    fn real_math_is_still_found() {
        let segs = segment("Energy $E = mc^2$, and $x$.\n\n$$\n\\sum_i x_i\n$$\n");
        assert_eq!(
            segs[0].formulas(),
            [
                Formula::new("E = mc^2", true),
                Formula::new("x", true),
                Formula::new("\\sum_i x_i", false)
            ]
        );
        assert_eq!(
            written(&segs),
            "Energy $E = mc^2$, and $x$.\n\n$$\\sum_i x_i$$"
        );
        // A closing `$` followed by a digit does not close.
        assert!(!has_math(&segment("between $5$10 and more")));
    }
}
