//! Jupyter notebook (.ipynb, nbformat 4.x) parsing for read-only viewing.
//!
//! A notebook is JSON: markdown/code cells plus serialized outputs (MIME
//! bundles). clew renders it natively — markdown through the richmd pipeline,
//! code through tree-sitter, images/SVG through iced — so nothing here touches
//! a webview or a kernel. Everything text-search-shaped (grep, the Ask agent,
//! explanations) consumes the *script projection*: the notebook flattened to a
//! jupytext-style `# %%` script whose line numbers are the notebook's canonical
//! "line" space (search hits, citations, outline entries all use them).

use serde::Deserialize;

/// Notebooks embed output images in their JSON, so opening and watching use
/// a larger file cap than plain source files.
pub const MAX_NOTEBOOK_BYTES: u64 = 64 * 1024 * 1024;

/// Largest embedded image kept (base64-decoded, or SVG text); bigger outputs
/// become a placeholder so one giant figure can't balloon the protocol frame.
const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
/// Cap per text output, so a runaway training log stays readable.
const MAX_TEXT_CHARS: usize = 20_000;

/// Whether this path is a Jupyter notebook.
pub fn is_notebook(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("ipynb"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CellKind {
    Markdown,
    Code,
    /// nbformat "raw" — shown as plain text.
    Raw,
}

/// One rendered-ready output of a code cell.
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    /// Stream/plain text, ANSI colors resolved into spans.
    Text {
        /// `(text, ansi_color)` runs; color is a 0–15 ANSI palette index.
        spans: Vec<(String, Option<u8>)>,
        stderr: bool,
    },
    /// A base64-decoded raster image (PNG/JPEG).
    Image {
        data: Vec<u8>,
    },
    Svg(String),
    /// Output clew doesn't render natively (interactive widgets, HTML-only);
    /// the label names what was skipped.
    Placeholder(String),
}

#[derive(Debug, Clone)]
pub struct Cell {
    pub kind: CellKind,
    pub source: String,
    /// 1-based first line of this cell's content in the script projection.
    pub proj_line: usize,
    pub outputs: Vec<Output>,
    pub execution_count: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct Notebook {
    /// Language key for highlighting code cells (tree-sitter key when known).
    pub language: String,
    pub cells: Vec<Cell>,
    /// The jupytext-style `# %%` script projection of the whole notebook.
    pub projection: String,
}

// -- raw JSON shape (tolerant: unknown fields ignored) ------------------------

#[derive(Deserialize)]
struct RawNotebook {
    #[serde(default)]
    cells: Vec<RawCell>,
    #[serde(default)]
    metadata: serde_json::Value,
}

#[derive(Deserialize)]
struct RawCell {
    #[serde(default)]
    cell_type: String,
    #[serde(default)]
    source: SourceLines,
    #[serde(default)]
    outputs: Vec<serde_json::Value>,
    #[serde(default)]
    execution_count: Option<u64>,
}

/// nbformat allows a cell's source (and text fields) as either one string or a
/// list of line strings.
#[derive(Deserialize, Default)]
#[serde(untagged)]
enum SourceLines {
    #[default]
    Missing,
    One(String),
    Many(Vec<String>),
}

impl SourceLines {
    fn join(self) -> String {
        match self {
            SourceLines::Missing => String::new(),
            SourceLines::One(s) => s,
            SourceLines::Many(v) => v.concat(),
        }
    }
}

/// Parse a notebook from its JSON source. Returns `None` when the JSON does not
/// look like a notebook at all (callers fall back to the plain-text view).
pub fn parse(json: &str) -> Option<Notebook> {
    let raw: RawNotebook = serde_json::from_str(json).ok()?;
    let language = language_of(&raw.metadata);
    let mut cells: Vec<Cell> = raw
        .cells
        .into_iter()
        .map(|c| {
            let kind = match c.cell_type.as_str() {
                "markdown" => CellKind::Markdown,
                "code" => CellKind::Code,
                _ => CellKind::Raw,
            };
            let outputs = if kind == CellKind::Code {
                c.outputs.iter().filter_map(parse_output).collect()
            } else {
                Vec::new()
            };
            Cell {
                kind,
                source: c.source.join(),
                proj_line: 0, // filled below, alongside the projection
                outputs,
                execution_count: c.execution_count,
            }
        })
        .collect();
    let projection = build_projection(&mut cells);
    Some(Notebook {
        language,
        cells,
        projection,
    })
}

/// Highlighting key for the notebook's language, from kernelspec/language_info.
fn language_of(metadata: &serde_json::Value) -> String {
    let name = metadata
        .pointer("/language_info/name")
        .or_else(|| metadata.pointer("/kernelspec/language"))
        .and_then(|v| v.as_str())
        .unwrap_or("python");
    // Normalize a few kernel spellings onto tree-sitter keys.
    match name.to_ascii_lowercase().as_str() {
        "python" | "python3" | "ipython" => "python",
        "javascript" | "nodejs" => "javascript",
        "typescript" => "typescript",
        "rust" => "rust",
        "bash" | "sh" => "bash",
        other => return other.to_string(),
    }
    .to_string()
}

/// One output value → the renderable it becomes, or `None` to drop it silently
/// (empty streams).
fn parse_output(v: &serde_json::Value) -> Option<Output> {
    let text_of = |v: &serde_json::Value| -> String {
        match v {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Array(a) => a
                .iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .concat(),
            other => other.to_string(),
        }
    };
    match v.get("output_type").and_then(|t| t.as_str())? {
        "stream" => {
            let text = text_of(v.get("text")?);
            if text.trim().is_empty() {
                return None;
            }
            let stderr = v.get("name").and_then(|n| n.as_str()) == Some("stderr");
            Some(Output::Text {
                spans: ansi_spans(&cap_text(&text)),
                stderr,
            })
        }
        "error" => {
            // The traceback carries the ANSI-colored panic; join its lines.
            let tb = v
                .get("traceback")
                .and_then(|t| t.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|l| l.as_str())
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_else(|| {
                    format!(
                        "{}: {}",
                        v.get("ename").and_then(|s| s.as_str()).unwrap_or("Error"),
                        v.get("evalue").and_then(|s| s.as_str()).unwrap_or("")
                    )
                });
            Some(Output::Text {
                spans: ansi_spans(&cap_text(&tb)),
                stderr: true,
            })
        }
        "execute_result" | "display_data" => {
            let data = v.get("data")?;
            // Prefer natively renderable MIME types, richest first.
            if let Some(svg) = data.get("image/svg+xml") {
                // The same cap as a raster image, judged BEFORE the text is
                // assembled: an SVG is still an image, and a multi-megabyte
                // plot used to be copied whole into the frame (and the view).
                let len = text_len(svg);
                if len > MAX_IMAGE_BYTES {
                    return Some(Output::Placeholder(format!(
                        "image/svg+xml ({} MB, too large)",
                        len / (1024 * 1024)
                    )));
                }
                return Some(Output::Svg(text_of(svg)));
            }
            for mime in ["image/png", "image/jpeg"] {
                if let Some(b64) = data.get(mime) {
                    let cleaned: String = text_of(b64)
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .collect();
                    // Reject on the ENCODED length, before decoding: base64
                    // is 4 chars per 3 bytes, so an oversized blob is known
                    // oversized without materializing a second, decoded copy
                    // of it first.
                    if cleaned.len() > MAX_IMAGE_BYTES / 3 * 4 + 4 {
                        return Some(Output::Placeholder(format!(
                            "{mime} ({} MB, too large)",
                            cleaned.len() / 4 * 3 / (1024 * 1024)
                        )));
                    }
                    if let Ok(bytes) = base64_decode(&cleaned) {
                        if bytes.len() <= MAX_IMAGE_BYTES {
                            return Some(Output::Image { data: bytes });
                        }
                        return Some(Output::Placeholder(format!(
                            "{mime} ({} MB, too large)",
                            bytes.len() / (1024 * 1024)
                        )));
                    }
                }
            }
            if let Some(text) = data.get("text/plain") {
                let text = text_of(text);
                if text.trim().is_empty() {
                    return None;
                }
                return Some(Output::Text {
                    spans: ansi_spans(&cap_text(&text)),
                    stderr: false,
                });
            }
            // HTML-only (interactive widgets, plotly, …): name what's skipped.
            let label = data
                .as_object()
                .and_then(|o| o.keys().next())
                .cloned()
                .unwrap_or_else(|| "output".into());
            Some(Output::Placeholder(label))
        }
        _ => None,
    }
}

/// The byte length of a MIME text field (one string, or a list of line
/// strings) without joining it.
fn text_len(v: &serde_json::Value) -> usize {
    match v {
        serde_json::Value::String(s) => s.len(),
        serde_json::Value::Array(a) => a.iter().filter_map(|x| x.as_str()).map(str::len).sum(),
        _ => 0,
    }
}

fn cap_text(s: &str) -> String {
    if s.chars().count() <= MAX_TEXT_CHARS {
        return s.to_string();
    }
    let capped: String = s.chars().take(MAX_TEXT_CHARS).collect();
    format!("{capped}\n… [truncated]")
}

/// Build the `# %%` script projection and stamp each cell's projection line.
fn build_projection(cells: &mut [Cell]) -> String {
    let mut out = String::new();
    let mut line = 1usize;
    let push = |s: &str, line: &mut usize, out: &mut String| {
        out.push_str(s);
        out.push('\n');
        *line += 1;
    };
    for (i, cell) in cells.iter_mut().enumerate() {
        if i > 0 {
            push("", &mut line, &mut out);
        }
        match cell.kind {
            CellKind::Markdown | CellKind::Raw => {
                push("# %% [markdown]", &mut line, &mut out);
                cell.proj_line = line;
                for l in cell.source.lines() {
                    push(&format!("# {l}"), &mut line, &mut out);
                }
                if cell.source.is_empty() {
                    push("#", &mut line, &mut out);
                }
            }
            CellKind::Code => {
                push("# %%", &mut line, &mut out);
                cell.proj_line = line;
                for l in cell.source.lines() {
                    push(l, &mut line, &mut out);
                }
                if cell.source.is_empty() {
                    push("", &mut line, &mut out);
                }
            }
        }
    }
    out
}

/// Cell magics whose body is still Python (`%%time` times the cell's code):
/// their cell is read as code; under any other (`%%bash`, `%%html`) the
/// cell is another language's, and read as none.
const PYTHON_CELL_MAGICS: &[&str] = &["time", "timeit", "capture", "prun", "debug"];

/// The script projection as a Python language server is to read it: an
/// IPython line magic or shell escape (`%matplotlib inline`, `!pip install
/// x`) is no Python, and a cell under another language's cell magic
/// (`%%bash`) holds none, so each such line is a comment — its first
/// character a `#`, the line no longer or shorter, so every position the
/// server answers with is one in the notebook's script.
///
/// A magic begins a statement, as IPython reads one: a line that goes on
/// from the one above — inside brackets, in a string over several lines,
/// after a `\` — is Python whatever it begins with (`% acc`, `!= b`, as
/// Black wraps them). Commented out, it took its operand and often a
/// closing bracket with it, and the server read nothing of the cells
/// below.
pub fn script_for_server(projection: &str) -> String {
    let mut out = String::with_capacity(projection.len());
    // In a code cell, and whether its body is commented out.
    let mut in_code = false;
    let mut foreign = false;
    let mut first = false;
    // Where the cell's Python stands as each line begins.
    let mut python = Statement::default();
    for line in projection.split_inclusive('\n') {
        let text = line.trim_end_matches(['\n', '\r']);
        if text.starts_with("# %%") {
            in_code = text == "# %%";
            foreign = false;
            first = true;
            python = Statement::default();
            out.push_str(line);
            continue;
        }
        let trimmed = text.trim_start();
        let magic =
            in_code && python.begins() && (trimmed.starts_with('%') || trimmed.starts_with('!'));
        if in_code && first && !trimmed.is_empty() {
            first = false;
            if let Some(name) = trimmed.strip_prefix("%%") {
                let name = name.split_whitespace().next().unwrap_or("");
                foreign = !PYTHON_CELL_MAGICS.contains(&name);
            }
        }
        if magic || (in_code && foreign && !trimmed.is_empty()) {
            let indent = text.len() - trimmed.len();
            out.push_str(&line[..indent]);
            out.push('#');
            out.push_str(&line[indent + trimmed.chars().next().map_or(0, char::len_utf8)..]);
        } else {
            if in_code {
                python.read(text);
            }
            out.push_str(line);
        }
    }
    out
}

/// Where a cell's Python stands between two of its lines: what keeps the
/// next line from beginning a statement of its own.
#[derive(Default)]
struct Statement {
    /// Brackets open: `(`, `[`, `{`.
    open: usize,
    /// The quote of a string over several lines (`"""`, `'''`) still open.
    quoted: Option<u8>,
    /// The line above ended in a `\`.
    continued: bool,
}

impl Statement {
    /// Whether the next line begins a statement.
    fn begins(&self) -> bool {
        self.open == 0 && self.quoted.is_none() && !self.continued
    }

    /// Read one line of Python (no line end). Bytes alone are looked at:
    /// every mark is ASCII, and no other character holds one.
    fn read(&mut self, line: &str) {
        let b = line.as_bytes();
        self.continued = false;
        let mut i = 0;
        while i < b.len() {
            if let Some(quote) = self.quoted {
                match b[i] {
                    b'\\' => i += 1,
                    c if c == quote && b[i..].starts_with(&[quote; 3]) => {
                        self.quoted = None;
                        i += 2;
                    }
                    _ => {}
                }
                i += 1;
                continue;
            }
            match b[i] {
                b'#' => return,
                quote @ (b'"' | b'\'') => {
                    if b[i..].starts_with(&[quote; 3]) {
                        self.quoted = Some(quote);
                        i += 3;
                        continue;
                    }
                    // A string of one line: to its closing quote, or the
                    // line's end.
                    i += 1;
                    while i < b.len() && b[i] != quote {
                        if b[i] == b'\\' {
                            i += 1;
                        }
                        i += 1;
                    }
                }
                b'(' | b'[' | b'{' => self.open += 1,
                b')' | b']' | b'}' => self.open = self.open.saturating_sub(1),
                b'\\' if i + 1 == b.len() => self.continued = true,
                _ => {}
            }
            i += 1;
        }
    }
}

impl Notebook {
    /// Index of the cell containing this 1-based projection line (the nearest
    /// cell starting at or before it).
    pub fn cell_at_line(&self, line: usize) -> usize {
        match self
            .cells
            .binary_search_by(|c| c.proj_line.cmp(&line.max(1)))
        {
            Ok(i) => i,
            Err(0) => 0,
            Err(i) => i - 1,
        }
    }

    /// Outline entries: markdown headings by their text, code cells by their
    /// first non-empty line. `(name, kind, proj_line, proj_end_line)`.
    pub fn outline(&self) -> Vec<(String, String, usize, usize)> {
        let mut out = Vec::new();
        for (i, cell) in self.cells.iter().enumerate() {
            let end = self
                .cells
                .get(i + 1)
                .map(|n| n.proj_line.saturating_sub(1))
                .unwrap_or_else(|| self.projection.lines().count());
            match cell.kind {
                CellKind::Markdown => {
                    // Only heading lines make the outline — prose cells would
                    // flood it.
                    if let Some(h) = cell.source.lines().find_map(|l| {
                        let t = l.trim_start();
                        t.starts_with('#')
                            .then(|| t.trim_start_matches('#').trim().to_string())
                            .filter(|s| !s.is_empty())
                    }) {
                        out.push((h, "section".to_string(), cell.proj_line, end));
                    }
                }
                CellKind::Code => {
                    let first = cell
                        .source
                        .lines()
                        .find(|l| !l.trim().is_empty())
                        .unwrap_or("")
                        .trim();
                    let mut name: String = first.chars().take(60).collect();
                    if name.is_empty() {
                        name = "(empty)".into();
                    }
                    let label = match cell.execution_count {
                        Some(n) => format!("[{n}] {name}"),
                        None => name,
                    };
                    out.push((label, "cell".to_string(), cell.proj_line, end));
                }
                CellKind::Raw => {}
            }
        }
        out
    }
}

// -- ANSI ---------------------------------------------------------------------

/// Split text carrying ANSI SGR escapes into `(run, color)` spans, where color
/// is a 0–15 palette index (30–37 → 0–7, 90–97 → 8–15; the last-seen foreground
/// wins; reset clears). Non-SGR escapes are stripped.
pub fn ansi_spans(text: &str) -> Vec<(String, Option<u8>)> {
    let mut spans: Vec<(String, Option<u8>)> = Vec::new();
    let mut current: Option<u8> = None;
    let mut run = String::new();
    let mut chars = text.chars().peekable();
    let flush = |run: &mut String, color: Option<u8>, spans: &mut Vec<(String, Option<u8>)>| {
        if !run.is_empty() {
            spans.push((std::mem::take(run), color));
        }
    };
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            run.push(c);
            continue;
        }
        // An escape: only CSI `…m` (SGR) changes color; everything else is
        // dropped, whole. An operating-system command to its end — a
        // terminal's hyperlink is one (`ESC ] 8 ; ; url BEL`), and its url
        // stood in the text, the escape alone dropped; a character set's
        // choice with its letter (`ESC ( B`, what `tput sgr0` writes).
        match chars.peek() {
            Some('[') => {}
            Some(']') => {
                chars.next();
                // Ended by BEL, or by ST (`ESC \`).
                while let Some(c) = chars.next() {
                    if c == '\x07' {
                        break;
                    }
                    if c == '\x1b' {
                        chars.next_if_eq(&'\\');
                        break;
                    }
                }
                continue;
            }
            Some('(' | ')') => {
                chars.next();
                chars.next();
                continue;
            }
            _ => continue,
        }
        // CSI: consume up to the final byte (@–~).
        chars.next();
        let mut params = String::new();
        let mut fin = ' ';
        for c in chars.by_ref() {
            if ('\x40'..='\x7e').contains(&c) {
                fin = c;
                break;
            }
            params.push(c);
        }
        if fin != 'm' {
            continue;
        }
        let next = sgr_color(&params, current);
        if next != current {
            flush(&mut run, current, &mut spans);
            current = next;
        }
    }
    flush(&mut run, current, &mut spans);
    spans
}

/// `text` without its escapes: what a program wrote, as words to read (a
/// runner's last line, searched for its verdict).
pub fn strip_ansi(text: &str) -> String {
    if !text.contains('\x1b') {
        return text.to_string();
    }
    ansi_spans(text).into_iter().map(|(run, _)| run).collect()
}

/// Apply an SGR parameter list to the current foreground color.
///
/// Extended colors come in two spellings: `38;5;N` / `38;2;r;g;b` (separate
/// parameters) and the ITU T.416 form `38:5:N` / `38:2::r:g:b` (one parameter
/// with sub-parameters). Background (`48`) and underline (`58`) colors use the
/// same shapes and are not rendered — but their operands must be CONSUMED, or
/// `48;5;31` reads as "background, blink, red foreground".
fn sgr_color(params: &str, current: Option<u8>) -> Option<u8> {
    let mut color = current;
    let mut parts = params.split(';');
    while let Some(part) = parts.next() {
        if part.contains(':') {
            let mut sub = part.split(':').map(|p| p.trim().parse::<u32>().ok());
            if sub.next().flatten() == Some(38) {
                color = extended_color(&mut sub.map(|p| p.unwrap_or(0)));
            }
            continue;
        }
        // An empty or unparsable parameter is 0 (ECMA-48), so `ESC[m` resets.
        match part.trim().parse::<u32>().unwrap_or(0) {
            0 | 39 => color = None,
            n @ 30..=37 => color = Some((n - 30) as u8),
            n @ 90..=97 => color = Some((n - 90 + 8) as u8),
            38 => {
                color = extended_color(&mut parts.by_ref().map(|p| p.trim().parse().unwrap_or(0)));
            }
            48 | 58 => {
                let _ = extended_color(&mut parts.by_ref().map(|p| p.trim().parse().unwrap_or(0)));
            }
            _ => {}
        }
    }
    color
}

/// Read an extended color's operands (`5;N` or `2;r;g;b`, the selector
/// first) off `operands`, consuming exactly them. A palette index below 16 is
/// one of the 16 colors spans carry; anything else drops to the default.
fn extended_color(operands: &mut impl Iterator<Item = u32>) -> Option<u8> {
    match operands.next() {
        Some(5) => operands.next().filter(|&idx| idx < 16).map(|idx| idx as u8),
        Some(2) => {
            // The colon form may carry an empty color-space id before r;g;b;
            // either way three components follow and are not representable.
            let _ = (operands.next(), operands.next(), operands.next());
            None
        }
        _ => None,
    }
}

// -- base64 -------------------------------------------------------------------

/// Minimal standard-alphabet base64 decoder (padding optional) — enough for
/// notebook image payloads without pulling in a dependency.
fn base64_decode(s: &str) -> Result<Vec<u8>, ()> {
    fn val(c: u8) -> Result<u32, ()> {
        match c {
            b'A'..=b'Z' => Ok((c - b'A') as u32),
            b'a'..=b'z' => Ok((c - b'a' + 26) as u32),
            b'0'..=b'9' => Ok((c - b'0' + 52) as u32),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(()),
        }
    }
    let bytes: Vec<u8> = s.bytes().filter(|&b| b != b'=').collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let mut acc = 0u32;
        for &b in chunk {
            acc = (acc << 6) | val(b)?;
        }
        match chunk.len() {
            4 => out.extend_from_slice(&[(acc >> 16) as u8, (acc >> 8) as u8, acc as u8]),
            3 => {
                let acc = acc << 6;
                out.extend_from_slice(&[(acc >> 16) as u8, (acc >> 8) as u8]);
            }
            2 => {
                let acc = acc << 12;
                out.push((acc >> 16) as u8);
            }
            _ => return Err(()),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NB: &str = r##"{
      "nbformat": 4,
      "metadata": { "kernelspec": { "language": "python3" } },
      "cells": [
        { "cell_type": "markdown", "source": ["# Title\n", "Some prose."] },
        { "cell_type": "code", "execution_count": 2,
          "source": "x = 1\nprint(x)",
          "outputs": [
            { "output_type": "stream", "name": "stdout", "text": ["1\n"] },
            { "output_type": "display_data",
              "data": { "image/png": "aGVsbG8=", "text/plain": "<Figure>" } },
            { "output_type": "execute_result",
              "data": { "text/html": "<table></table>", "text/plain": ["df head"] } }
          ] },
        { "cell_type": "code", "source": [], "outputs": [
            { "output_type": "execute_result", "data": { "application/vnd.plotly.v1+json": {} } }
        ] }
      ]
    }"##;

    #[test]
    fn parses_cells_language_and_outputs() {
        let nb = parse(NB).expect("parses");
        assert_eq!(nb.language, "python");
        assert_eq!(nb.cells.len(), 3);
        assert_eq!(nb.cells[0].kind, CellKind::Markdown);
        assert_eq!(nb.cells[0].source, "# Title\nSome prose.");
        let code = &nb.cells[1];
        assert_eq!(code.execution_count, Some(2));
        // stream text, image (decoded), and the text/plain side of the html result.
        assert_eq!(code.outputs.len(), 3);
        assert!(matches!(
            &code.outputs[0],
            Output::Text { stderr: false, .. }
        ));
        assert!(matches!(&code.outputs[1], Output::Image { data } if data == b"hello"));
        assert!(
            matches!(&code.outputs[2], Output::Text { spans, .. } if spans[0].0.contains("df head"))
        );
        // Plotly-only output becomes a named placeholder.
        assert!(matches!(&nb.cells[2].outputs[0], Output::Placeholder(l) if l.contains("plotly")));
    }

    #[test]
    fn projection_maps_cells_to_lines() {
        let nb = parse(NB).expect("parses");
        let lines: Vec<&str> = nb.projection.lines().collect();
        assert_eq!(lines[0], "# %% [markdown]");
        assert_eq!(lines[1], "# # Title");
        assert_eq!(lines[2], "# Some prose.");
        // Cells know their first content line, and lookup inverts it.
        assert_eq!(nb.cells[0].proj_line, 2);
        assert_eq!(
            nb.cells[1].proj_line,
            lines.iter().position(|l| *l == "x = 1").unwrap() + 1
        );
        assert_eq!(nb.cell_at_line(2), 0);
        assert_eq!(nb.cell_at_line(nb.cells[1].proj_line + 1), 1);
        assert_eq!(nb.cell_at_line(9999), 2);
    }

    #[test]
    fn outline_lists_headings_and_code_cells() {
        let nb = parse(NB).expect("parses");
        let outline = nb.outline();
        assert_eq!(outline[0].0, "Title");
        assert_eq!(outline[0].1, "section");
        assert!(outline[1].0.contains("[2] x = 1"));
        assert_eq!(outline[1].1, "cell");
    }

    #[test]
    fn ansi_spans_color_and_strip() {
        let spans = ansi_spans("plain \x1b[31mred\x1b[0m \x1b[92mgreen\x1b[39m end");
        assert_eq!(
            spans,
            vec![
                ("plain ".to_string(), None),
                ("red".to_string(), Some(1)),
                (" ".to_string(), None),
                ("green".to_string(), Some(10)),
                (" end".to_string(), None),
            ]
        );
        // Non-SGR escapes (cursor moves) are stripped silently.
        let spans = ansi_spans("a\x1b[2Kb");
        assert_eq!(spans, vec![("ab".to_string(), None)]);
        // A hyperlink is its words, without its address — ended by BEL or
        // by ST — and a character set's choice is nothing.
        assert_eq!(
            strip_ansi("see \x1b]8;;https://example.com\x07the docs\x1b]8;;\x1b\\ now\x1b(B."),
            "see the docs now."
        );
        assert_eq!(
            strip_ansi("test adds ... \x1b[32mok\x1b[m"),
            "test adds ... ok"
        );
        assert_eq!(strip_ansi("plain"), "plain");
    }

    /// Background and underline colors consume their operands instead of
    /// leaking them into the foreground: `48;5;31` is a background, not red
    /// text. Both extended-color spellings are understood.
    #[test]
    fn background_colors_do_not_color_the_text() {
        assert_eq!(
            ansi_spans("\x1b[48;5;31mbg\x1b[0m"),
            vec![("bg".to_string(), None)]
        );
        assert_eq!(
            ansi_spans("\x1b[31;48;2;10;20;30mx"),
            vec![("x".to_string(), Some(1))],
            "the red foreground survives a truecolor background"
        );
        assert_eq!(
            ansi_spans("\x1b[48;2;1;2;3;32mx"),
            vec![("x".to_string(), Some(2))],
            "parameters after a background keep applying"
        );
        assert_eq!(
            ansi_spans("\x1b[38:5:2mx\x1b[m y"),
            vec![("x".to_string(), Some(2)), (" y".to_string(), None)]
        );
        assert_eq!(
            ansi_spans("\x1b[48:5:1;33mx"),
            vec![("x".to_string(), Some(3))]
        );
        assert_eq!(
            ansi_spans("\x1b[38:2::10:20:30mx"),
            vec![("x".to_string(), None)]
        );
        assert_eq!(
            ansi_spans("\x1b[58;5;4;35mx"),
            vec![("x".to_string(), Some(5))],
            "an underline color is skipped too"
        );
    }

    /// An SVG output is an image and gets the image cap, judged before its
    /// text is assembled.
    #[test]
    fn oversized_svg_becomes_a_placeholder() {
        let big = format!("<svg>{}</svg>", "x".repeat(MAX_IMAGE_BYTES));
        let v = serde_json::json!({
            "output_type": "display_data",
            "data": { "image/svg+xml": [big.clone()] }
        });
        match parse_output(&v) {
            Some(Output::Placeholder(p)) => assert!(p.contains("too large"), "{p}"),
            other => panic!(
                "expected a placeholder, got {:?}",
                other.map(|_| "an output")
            ),
        }
        let v = serde_json::json!({
            "output_type": "display_data",
            "data": { "image/svg+xml": "<svg/>" }
        });
        assert_eq!(parse_output(&v), Some(Output::Svg("<svg/>".to_string())));
    }

    #[test]
    fn base64_roundtrip() {
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode("aGVsbG8").unwrap(), b"hello");
        assert!(base64_decode("!!!").is_err());
    }

    /// An oversized embedded image is rejected on its ENCODED length — the
    /// placeholder appears without a decoded copy ever being materialized.
    #[test]
    fn oversized_image_is_rejected_before_decoding() {
        // 4 chars per 3 bytes: this encodes to > MAX_IMAGE_BYTES decoded.
        let b64 = "A".repeat(MAX_IMAGE_BYTES / 3 * 4 + 8);
        let v = serde_json::json!({
            "output_type": "display_data",
            "data": { "image/png": b64 }
        });
        match parse_output(&v) {
            Some(Output::Placeholder(p)) => assert!(p.contains("too large"), "{p}"),
            other => panic!("expected a placeholder, got {other:?}"),
        }
    }

    #[test]
    fn non_notebook_json_is_rejected_gracefully() {
        assert!(parse("not json").is_none());
        // Valid JSON but no cells: parses to an empty notebook rather than None
        // (nbformat tolerates it), which renders as an empty file.
        let nb = parse("{}").expect("tolerant");
        assert!(nb.cells.is_empty());
    }

    /// A line that goes on from the one above is Python, whatever it
    /// begins with: `%` and `!=` as Black wraps them inside brackets, a
    /// line of a string over several lines, one after a `\`. A magic after
    /// the statement ends is one again, and so is one in the next cell
    /// whatever the cell above left open.
    #[test]
    fn a_line_that_goes_on_is_no_magic() {
        let projection = "\
# %%
msg = (
    \"accuracy %.2f (%s)\"
    % (acc, name)
)
if (
    a
    != b
):
    pass
%time run()
query = \"\"\"
%s rows # not a comment
!important
\"\"\"
total = 1 + \\
    !x
!ls
values = [1, 2  # a bracket ) in a comment

# %%
%matplotlib inline
";
        let script = script_for_server(projection);
        let expected = "\
# %%
msg = (
    \"accuracy %.2f (%s)\"
    % (acc, name)
)
if (
    a
    != b
):
    pass
#time run()
query = \"\"\"
%s rows # not a comment
!important
\"\"\"
total = 1 + \\
    !x
#ls
values = [1, 2  # a bracket ) in a comment

# %%
#matplotlib inline
";
        assert_eq!(script, expected);
        assert_eq!(script.len(), projection.len());
    }

    /// The script a language server reads: magics and shell escapes, and a
    /// cell in another language's cell magic, are comments; nothing moves.
    #[test]
    fn the_servers_script_comments_out_what_is_no_python() {
        let projection = "\
# %% [markdown]
# %pip in prose stays prose

# %%
%matplotlib inline
import pandas as pd
!pip install x
    %timeit pd.Series()

# %%
%%bash
echo hi
ls

# %%
%%time
total = 1 + 1
";
        let script = script_for_server(projection);
        let expected = "\
# %% [markdown]
# %pip in prose stays prose

# %%
#matplotlib inline
import pandas as pd
#pip install x
    #timeit pd.Series()

# %%
#%bash
#cho hi
#s

# %%
#%time
total = 1 + 1
";
        assert_eq!(script, expected);
        // Every line in its place, every column too.
        for (a, b) in projection.lines().zip(script.lines()) {
            assert_eq!(a.chars().count(), b.chars().count(), "{a:?}");
        }
    }
}
