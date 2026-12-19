//! Native math + mermaid → SVG, in-process (no webview, no helper binary).
//! Math goes through RaTeX (KaTeX-compatible, glyph outlines embedded) to a
//! [`MathPiece`], whose picture is made at the size it is read at
//! (`crate::formula`); mermaid through `mermaid-rs-renderer` to an SVG that
//! `richmd::prepare_svg` then recolors/sizes for the active theme.
//!
//! These are libraries fed model output. Three guards keep one bad unit from
//! costing more than itself: sources past a size or nesting limit are refused
//! before they reach a renderer (deep nesting is what recurses deepest, and a
//! stack overflow aborts the process — no `catch_unwind` contains it); a
//! panic is caught; and [`run_guarded`] runs it on its own thread with a large
//! stack and a deadline, so a runaway render neither blocks the batch behind
//! it nor exhausts the caller's stack.

use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::Duration;

use ratex_layout::layout_box::{BoxContent, LayoutBox};
use ratex_parser::ParseNode;

use crate::formula::Formula;
use crate::tr;

mod terms;

/// Longest TeX source rendered: far past any real equation.
const MAX_TEX_BYTES: usize = 16 * 1024;
/// Deepest `{`/`[`/`(` nesting of TeX rendered. The parser and the layout
/// recurse on groups.
const MAX_TEX_DEPTH: usize = 64;
/// Longest mermaid source rendered: far past any diagram the explanations
/// draw (a dozen nodes).
const MAX_MERMAID_BYTES: usize = 64 * 1024;
/// Deepest bracket or `subgraph … end` nesting of mermaid rendered.
const MAX_MERMAID_DEPTH: usize = 32;

/// Stack for one guarded render: the default 2 MiB of a spawned thread is
/// what a deeply nested source overflowed. Reserved, not committed, so
/// generous is cheap.
pub const RENDER_STACK_BYTES: usize = 64 * 1024 * 1024;
/// How long one render may take before its unit is given up on.
pub const RENDER_DEADLINE: Duration = Duration::from_secs(10);

/// Deepest nesting of `(`/`[`/`{` in `src`, not counting a bracket escaped
/// with a backslash (`\{` is a literal brace in TeX).
fn bracket_depth(src: &str) -> usize {
    let (mut depth, mut deepest, mut escaped) = (0usize, 0usize, false);
    for c in src.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '(' | '[' | '{' => {
                depth += 1;
                deepest = deepest.max(depth);
            }
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

/// Deepest `subgraph … end` nesting of a mermaid source.
fn subgraph_depth(src: &str) -> usize {
    let (mut depth, mut deepest) = (0usize, 0usize);
    for line in src.lines() {
        let word = line.split_whitespace().next().unwrap_or("");
        if word == "subgraph" {
            depth += 1;
            deepest = deepest.max(depth);
        } else if word == "end" {
            depth = depth.saturating_sub(1);
        }
    }
    deepest
}

/// A formula typeset, or a piece of one (a Lean goal's, see
/// `app::leanmath`): its ink, and its box in ems, so pieces stand on one
/// baseline and a line is as tall as what is on it.
#[derive(Debug, Clone, PartialEq)]
pub struct MathPiece {
    /// SVG markup with no root of its own, [`UNITS_PER_EM`] units an em from
    /// the top left corner of its box. What is of no colour of its own is
    /// [`INK`].
    pub ink: String,
    /// Its box: how wide, how far above the baseline, how far below.
    pub width: f32,
    pub height: f32,
    pub depth: f32,
    /// Its number (`\tag{1}`), or its lines' numbers: on its own baseline,
    /// and at the end of the line it stands on. Against the formula, `x (1)`
    /// was a product.
    pub number: Option<Box<MathPiece>>,
}

/// How many units of an ink's coordinates are one em.
pub const UNITS_PER_EM: f32 = 40.0;

/// What a formula is drawn in where its TeX asks for no colour (solid
/// black, as RaTeX writes it): the colour of the words it stands among.
pub const INK: &str = "rgba(0,0,0,1)";

/// What `tex` is made of, or `None` if it doesn't parse (or is past the size
/// or nesting limit).
pub fn nodes(tex: &str) -> Option<Vec<ParseNode>> {
    if tex.len() > MAX_TEX_BYTES || bracket_depth(tex) > MAX_TEX_DEPTH {
        return None;
    }
    let set = terms::known(tex);
    // (Braces it did not need to be written with count, too.)
    if bracket_depth(&set) > MAX_TEX_DEPTH + MAX_TEX_DEPTH {
        return None;
    }
    ratex_parser::parse(&set).ok()
}

/// Typeset `tex`, or `None` if it has no nodes ([`nodes`]).
pub fn math_piece(tex: &str) -> Option<MathPiece> {
    let mut nodes = nodes(tex)?;
    let tag = nodes
        .iter()
        .position(|node| matches!(node, ParseNode::Tag { .. }));
    let tag = tag.map(|at| nodes.remove(at));
    let mut formula = laid_out(&nodes)?;
    let number = match tag {
        Some(tag) => Some(laid_out(&[tag])?),
        None => numbers_apart(&mut formula),
    };
    let mut piece = drawn(&formula)?;
    if let Some(number) = number {
        piece.number = Some(Box::new(drawn(&number)?));
    }
    Some(piece)
}

/// `nodes` laid out, unless what they ask to be drawn is past all measure: a
/// dashed line a mile long is a million dashes.
fn laid_out(nodes: &[ParseNode]) -> Option<LayoutBox> {
    let boxed = ratex_layout::layout(nodes, &ratex_layout::LayoutOptions::default());
    ratex_layout::validate_layout(&boxed).ok()?;
    Some(boxed)
}

/// Where `formula` is lines alone (`align`) and some of them are numbered:
/// their numbers, taken out of it, each on its own line's baseline still.
fn numbers_apart(formula: &mut LayoutBox) -> Option<LayoutBox> {
    if let BoxContent::HBox(parts) = &mut formula.content {
        let [lines] = parts.as_mut_slice() else {
            return None;
        };
        let numbers = numbers_apart(lines)?;
        formula.width = lines.width;
        return Some(numbers);
    }
    let mut numbers = formula.clone();
    let BoxContent::Array {
        array_inner_width,
        tag_col_width,
        ..
    } = &mut formula.content
    else {
        return None;
    };
    if *tag_col_width <= 0.0 {
        return None;
    }
    formula.width = *array_inner_width;
    *tag_col_width = 0.0;
    if let BoxContent::Array {
        cells,
        col_separators,
        hlines_before_row,
        array_inner_width,
        tag_gap_em,
        tag_col_width,
        ..
    } = &mut numbers.content
    {
        cells.iter_mut().for_each(Vec::clear);
        col_separators.clear();
        hlines_before_row.clear();
        (*array_inner_width, *tag_gap_em) = (0.0, 0.0);
        numbers.width = *tag_col_width;
    }
    Some(numbers)
}

/// `formula` as a piece.
fn drawn(formula: &LayoutBox) -> Option<MathPiece> {
    let list = ratex_layout::to_display_list(formula);
    let svg = ratex_svg::render_to_svg(
        &list,
        &ratex_svg::SvgOptions {
            font_size: f64::from(UNITS_PER_EM),
            padding: 0.0,
            embed_glyphs: true,
            ..Default::default()
        },
    );
    let piece = MathPiece {
        ink: svg
            .get(svg.find('>')? + 1..svg.rfind("</svg>")?)?
            .to_string(),
        width: list.width as f32,
        height: list.height as f32,
        depth: list.depth as f32,
        number: None,
    };
    let sane = |v: f32| v.is_finite() && (0.0..=400.0).contains(&v);
    (sane(piece.width) && sane(piece.height) && sane(piece.depth)).then_some(piece)
}

/// [`math_piece`] for a formula of a text: one in a line of it is set as TeX
/// sets `$…$` — a fraction small, a sum's limits beside it — so the line it
/// is in stays a line; one on its own is set as `$$…$$` is.
pub fn formula_piece(formula: &Formula) -> Option<MathPiece> {
    if !formula.inline {
        return math_piece(&formula.tex);
    }
    // In a group: what is `a \over b` of it is all of it. And a number has
    // no end of a line to stand at (`\tag*{…}`).
    let number = match formula.tex.contains("\\tag") {
        true => r"\def\tag#1#2{\quad#2}",
        false => "",
    };
    math_piece(&format!("{number}\\textstyle{{{}}}", formula.tex))
}

/// What came of a batch: each key, and its piece, or `None` for what is not
/// TeX read here.
pub type Pieces = Vec<(u64, Option<MathPiece>)>;

/// How long one piece may take when it is drawn on its own, after the
/// batch it was in did not come back.
const PIECE_DEADLINE: Duration = Duration::from_secs(2);

/// A batch being typeset, on a thread of its own ([`start_guarded`]).
pub struct Typesetting<T> {
    batch: Vec<(u64, T)>,
    piece: fn(&T) -> Option<MathPiece>,
    running: Running<Pieces>,
}

impl<T: Clone + Send + 'static> Typesetting<T> {
    pub fn start(batch: Vec<(u64, T)>, piece: fn(&T) -> Option<MathPiece>) -> Self {
        let together = batch.clone();
        let running = start_guarded(RENDER_STACK_BYTES, move || {
            together
                .iter()
                .map(|(key, item)| (*key, piece(item)))
                .collect()
        });
        Typesetting {
            batch,
            piece,
            running,
        }
    }

    /// All of it, if it is done within `wait`; else the batch, still under
    /// way.
    pub fn within(self, wait: Duration) -> Result<Pieces, Self> {
        match self.running.ended(wait) {
            Some(Guarded::Done(pieces)) => Ok(pieces),
            _ => Err(self),
        }
    }

    /// All of it, waited for. Should the batch panic or run out of time,
    /// each is typeset again on its own, so one bad formula costs only
    /// itself.
    pub fn finish(self) -> Pieces {
        let piece = self.piece;
        self.within(RENDER_DEADLINE).unwrap_or_else(|failed| {
            let alone = |(key, item): (u64, T)| {
                let drawn = run_guarded(RENDER_STACK_BYTES, PIECE_DEADLINE, move || piece(&item));
                match drawn {
                    Guarded::Done(piece) => (key, piece),
                    Guarded::Crashed(_) | Guarded::TimedOut => (key, None),
                }
            };
            failed.batch.into_iter().map(alone).collect()
        })
    }
}

/// Typeset every piece of `batch` (a key, and its TeX) and wait for it
/// ([`Typesetting`]).
pub fn math_pieces_guarded(batch: Vec<(u64, String)>) -> Pieces {
    Typesetting::start(batch, |tex| math_piece(tex)).finish()
}

/// Render a mermaid diagram to a self-contained SVG, or `None` if it doesn't
/// parse (or is past the size or nesting limit). `mermaid-rs-renderer` emits a
/// fixed light "slate" palette; that raw output is kept theme-independent
/// (cached to disk as-is) and remapped onto the active theme later, at
/// `prepare_svg` time — so a diagram follows a light/dark switch instead of
/// freezing the theme it was first rendered in.
pub fn mermaid_svg(src: &str) -> Option<String> {
    if src.len() > MAX_MERMAID_BYTES
        || bracket_depth(src) > MAX_MERMAID_DEPTH
        || subgraph_depth(src) > MAX_MERMAID_DEPTH
    {
        return None;
    }
    mermaid_rs_renderer::render(src).ok()
}

/// How one render run through [`run_guarded`] ended.
#[derive(Debug, PartialEq)]
pub enum Guarded<T> {
    /// It returned.
    Done(T),
    /// It panicked (with the panic's message, cut to 120 chars), or no thread
    /// could be started for it.
    Crashed(String),
    /// It was still running at the deadline. A thread cannot be stopped from
    /// outside: it is left to finish (or spin) on its own, detached, and the
    /// caller moves on.
    TimedOut,
}

/// A render under way on a thread of its own ([`start_guarded`]), or why
/// none could be started for it.
pub struct Running<T>(Result<Receiver<std::thread::Result<T>>, String>);

impl<T> Running<T> {
    /// How it ended, if it has within `wait`: `None` while it still runs.
    pub fn ended(&self, wait: Duration) -> Option<Guarded<T>> {
        let outcome = match &self.0 {
            Ok(outcome) => outcome,
            Err(none) => return Some(Guarded::Crashed(none.clone())),
        };
        Some(match outcome.recv_timeout(wait) {
            Ok(Ok(value)) => Guarded::Done(value),
            Ok(Err(panic)) => {
                let what = panic
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| panic.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| tr!("unknown error").into());
                Guarded::Crashed(what.chars().take(120).collect())
            }
            Err(RecvTimeoutError::Timeout) => return None,
            // The thread ended without reporting — only an abort does that,
            // and an abort takes this process with it — or what it reported
            // was read before.
            Err(RecvTimeoutError::Disconnected) => {
                Guarded::Crashed(tr!("the renderer stopped").into())
            }
        })
    }
}

/// Start `render` on a thread of its own with `stack_bytes` of stack.
/// `catch_unwind` alone (on the caller's thread) contained a renderer's
/// panics but neither a runaway loop — the batch, and every diagram queued
/// behind the unit, waited forever — nor recursion deeper than the stack,
/// which aborts the whole process.
pub fn start_guarded<T: Send + 'static>(
    stack_bytes: usize,
    render: impl FnOnce() -> T + Send + 'static,
) -> Running<T> {
    let (tx, rx) = sync_channel(1);
    let spawned = std::thread::Builder::new()
        .name("clew-render".into())
        .stack_size(stack_bytes)
        .spawn(move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(render));
            let _ = tx.send(outcome);
        });
    Running(match spawned {
        Ok(_) => Ok(rx),
        Err(e) => Err(tr!("no render thread: {error}", error = e)),
    })
}

/// Run `render` guarded ([`start_guarded`]), waiting at most `deadline` for
/// it.
pub fn run_guarded<T: Send + 'static>(
    stack_bytes: usize,
    deadline: Duration,
    render: impl FnOnce() -> T + Send + 'static,
) -> Guarded<T> {
    start_guarded(stack_bytes, render)
        .ended(deadline)
        .unwrap_or(Guarded::TimedOut)
}

/// Draw the mermaid diagram `src` under [`run_guarded`] with
/// [`RENDER_STACK_BYTES`] and [`RENDER_DEADLINE`]: what an SVG batch should
/// call per unit.
pub fn render_guarded(src: &str) -> Guarded<Option<String>> {
    render_guarded_within(src, RENDER_DEADLINE)
}

/// [`render_guarded`], given up on after `deadline`.
fn render_guarded_within(src: &str, deadline: Duration) -> Guarded<Option<String>> {
    let src = src.to_string();
    run_guarded(RENDER_STACK_BYTES, deadline, move || mermaid_svg(&src))
}

/// Map mermaid-rs's default slate palette onto clew's active theme.
pub fn recolor_mermaid(svg: &str) -> String {
    const STATE_HEAD: &str = "hsl(210.0000000000, 40.0000000000%, 94.0392150879%)";
    const STATE_GROUND: &str = "hsl(210.0000000000, 28.0000000000%, 100.0000000000%)";
    // (slate default, dark target, light target): page bg, node fill, label
    // text, edges/arrowheads, node borders; a group's ground and edge, what
    // is at work in a sequence; a note's ground and edge; the head and the
    // ground of a state with states in it; a commit's name.
    const MAP: &[(&str, &str, &str)] = &[
        ("#FFFFFF", "#282c34", "#fafafa"),
        ("#F8FAFC", "#2d323c", "#eef0f3"),
        ("#0F172A", "#dfe4ec", "#383a42"),
        ("#64748B", "#7d8799", "#6b7280"),
        ("#94A3B8", "#565d6b", "#cfd3d9"),
        ("#F1F5F9", "#23272f", "#f6f7f9"),
        ("#CBD5E1", "#474e5b", "#dcdfe4"),
        ("#E2E8F0", "#3a404c", "#e2e5ea"),
        ("#FFF7ED", "#3a3228", "#fff7ed"),
        ("#FDBA74", "#8a6a45", "#fdba74"),
        (STATE_HEAD, "#2d323c", "#eef0f3"),
        (STATE_GROUND, "#23272f", "#f6f7f9"),
        ("#ffffde", "#3a404c", "#ffffde"),
        ("#000021", "#dfe4ec", "#000021"),
    ];
    let light = crate::theme::is_light();
    let mut out = svg.to_string();
    for (from, dark, lt) in MAP {
        out = out.replace(from, if light { lt } else { dark });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mermaid renderer writes a font cache under `$XDG_CACHE_HOME` (else
    /// `$HOME/.cache`): every render test primes the suite's isolation first,
    /// which points that into the suite's temp directory.
    fn isolated() {
        crate::app::tests::isolated_data_dir();
    }

    /// A formula's ink is markup alone, for a picture's root to hold, set
    /// from its box's corner; what its TeX gives a colour of its own is in
    /// that colour, the rest in the ink the words' colour takes the place of.
    #[test]
    fn math_is_typeset_as_ink_in_a_box() {
        isolated();
        let piece = math_piece(r"\frac{1}{2} + \sqrt{x}").expect("valid math is typeset");
        assert!(piece.ink.starts_with('<') && !piece.ink.contains("<svg"));
        assert!(!piece.ink.contains("</svg>"));
        assert!(piece.ink.contains(INK));
        assert!(piece.width > 1.5 && piece.height > 0.8 && piece.depth > 0.2);
        let red = math_piece(r"a + \textcolor{red}{b}").expect("typeset");
        assert!(red.ink.contains(INK) && red.ink.contains("rgba(255,0,0,1)"));
        // A fraction in a line is set small, on its own as large as it is.
        let set = |inline| formula_piece(&Formula::new(r"\frac{1}{2}", inline)).unwrap();
        assert!(set(true).height < 0.9 * set(false).height);
    }

    /// `tex` as a formula on its own.
    fn on_its_own(tex: &str) -> MathPiece {
        let piece = formula_piece(&Formula::new(tex, false));
        piece.unwrap_or_else(|| panic!("not set: {tex}"))
    }

    /// What LaTeX has and the renderer does not is set as what it means: to
    /// the stroke what its own commands set. Every entry of the tables is
    /// tried.
    #[test]
    fn what_the_renderer_does_not_have_is_set_as_what_it_means() {
        isolated();
        let same = [
            (r"\newcommand{\R}{\mathbb{R}} x \in \R", r"x \in \mathbb{R}"),
            (
                r"\renewcommand{\vec}[1]{\mathbf{#1}} \vec{x}",
                r"\mathbf{x}",
            ),
            // What a command is given is put in its words, too.
            (
                r"\newcommand{\say}[1]{\text{so #1}} \say{it}",
                r"\text{so it}",
            ),
            (
                r"\DeclareMathOperator{\Tr}{Tr} \Tr A",
                r"\operatorname{Tr} A",
            ),
            (
                r"\DeclareMathOperator*{\argmin}{arg\,min} \argmin_x f",
                r"\operatorname*{arg\,min}_x f",
            ),
            (r"a = b \label{eq:one}", "a = b"),
            (r"\require{cancel} \cancel{x}", r"\cancel{x}"),
            (r"\mbox {if }x", r"\text{if }x"),
            (r"\ensuremath{a}", "a"),
            (r"\text{so \ensuremath{\alpha_1}}", r"\text{so $\alpha_1$}"),
            (r"\tag{1} a = b", r"a = b \tag{1}"),
            (r"\mathbbm{E}", r"\mathbb{E}"),
            (r"\mathds{E}", r"\mathbb{E}"),
            (r"\strut a", r"\mathstrut a"),
            (r"a\mspace{9mu}b", r"a\mskip9mu b"),
            (r"\qed", r"\square"),
            (r"a \hdots b", r"a \ldots b"),
            (r"\idotsint f", r"\int\!\cdots\!\int f"),
            (r"\mathop{\mathrm{lim}}_x f", r"\operatorname*{lim}_x f"),
            (r"f\mathop{}\!\mathrm{d}x", r"f\,\mathrm{d}x"),
            (r"\scr F", r"\mathscr F"),
            (r"\overarc{AB}", r"\overgroup{AB}"),
            (r"\overparen{AB}", r"\overgroup{AB}"),
            (r"\underparen{AB}", r"\undergroup{AB}"),
            (r"\prescript{14}{6}{C}", "{}^{14}_{6}{C}"),
            (
                r"\sideset{}{'}\sum_k a",
                r"\operatorname*{\sum\nolimits'}_k a",
            ),
            (
                r"\matrix{a & b \cr c & d}",
                r"\begin{matrix} a & b \\ c & d \end{matrix}",
            ),
            (
                r"\pmatrix{a & b \cr c & d}",
                r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
            ),
            (
                r"\cases{a & b \cr c & d}",
                r"\begin{cases} a & b \\ c & d \end{cases}",
            ),
            (
                r"\eqalign{a &= b \cr c &= d}",
                r"\begin{aligned} a &= b \\ c &= d \end{aligned}",
            ),
            (
                r"\displaylines{a \\ b}",
                r"\begin{gathered} a \\ b \end{gathered}",
            ),
            (r"\vspace{1em}a\vspace*{2mm}", "a"),
            (r"\sqrt[\leftroot{-1}\uproot{2}n]{x}", r"\sqrt[n]{x}"),
            (
                r"\begin{array}{cc} \toprule a & b \\ \cmidrule(lr){1-2} \midrule c & d \\ \cline{1-2} e & f \\ \bottomrule \end{array}",
                r"\begin{array}{cc} \hline a & b \\ \hline c & d \\ e & f \\ \hline \end{array}",
            ),
            (r"\iiiint f", r"\iint\!\!\!\iint f"),
            (
                r"\textstyle\bigtimes_i",
                r"\textstyle\operatorname*{\Large\times}_i",
            ),
            (r"\nicefrac{1}{2}", r"{}^{1}\!/_{2}"),
            (r"\sfrac{1}{2}", r"{}^{1}\!/_{2}"),
            (r"\flatfrac{1}{2}", "{1}/{2}"),
            (r"\abs{x}", r"\left|x\right|"),
            (r"\norm{x}", r"\left\lVert x\right\rVert"),
            (r"\cancelto{0}{x}", r"\cancel{x}^{\;0}"),
            (r"\widering{x}", r"\overset{\circ}{x}"),
            (r"\cramped{x^2}", "{x^2}"),
            (r"\shoveleft{a} \shoveright{b}", "a b"),
            (
                r"\smashoperator[r]{\sum_x} \smashoperator{\sum_x}",
                r"\sum_x \sum_x",
            ),
            (
                r"\buildrel \overline{a} \over b + \root 3 \of {x}",
                r"\overset{\overline{a}}{b} + \sqrt[3]{x}",
            ),
            (
                r"\makebox[0pt][c]{a} \makebox{b} \framebox[2cm]{c}",
                r"\text{a} \text{b} \fbox{c}",
            ),
            (
                r"\scalebox{2}{a} \scalebox{1}[2]{b} \resizebox{1cm}{!}{c}",
                r"\text{a} \text{b} \text{c}",
            ),
            (
                r"\centerline{a} \vbox{b} \parbox[t]{2cm}{c}",
                r"\text{a} \text{b} \text{c}",
            ),
            (r"\mathcolor{blue}{x}", r"\textcolor{blue}{x}"),
            (
                r"\begin{align*} a &= b \\ \intertext{so} c &= d \\ \shortintertext{and} e &= f \end{align*}",
                r"\begin{align*} a &= b \\ \text{so} \\ c &= d \\ \text{and} \\ e &= f \end{align*}",
            ),
            (
                r"\mathbbmss{E} \mathup{d} \mathbfit{x} \mathbfsf{y}",
                r"\mathbb{E} \mathrm{d} \boldsymbol{x} \mathbf{y}",
            ),
            (
                r"\wideparen{AB} \undertilde{x}",
                r"\overgroup{AB} \utilde{x}",
            ),
            (r"\accentset{a}{x}", r"\overset{a}{x}"),
            (r"\varoint f", r"\oint f"),
            (r"A \nsubset B \nsupset C", r"A \not\subset B \not\supset C"),
            (
                r"X \Perp Y \indep Z \independent W",
                r"X \perp\!\!\!\perp Y \perp\!\!\!\perp Z \perp\!\!\!\perp W",
            ),
            (r"\Q \subset \C", r"\mathbb{Q} \subset \mathbb{C}"),
            (
                r"a \relbar\joinrel\Relbar b \arrowvert c",
                r"a \mathrel{-}\mathrel{\mkern-3mu}\mathrel{=} b \vert c",
            ),
            (r"20\,\celsius", r"20\,{}^{\circ}\mathrm{C}"),
            (
                r"\text{20\textdegree\ \textbullet\ a\textendash b\textemdash c\texttrademark\ \euro}",
                "\\text{20\\degree\\ •\\ a–b—c™\\ €}",
            ),
            (
                r"\text{\ss \ae \AE \oe \OE \o \O \l \L \i \j}",
                r"\text{ßæÆœŒøØłŁıȷ}",
            ),
            (
                r"\noindent\centering a\hfil\hss\null\par\bigskip\medskip\smallskip b\xspace\protect\break\linebreak\displaybreak c",
                "a b c",
            ),
            (
                r"\begin{multlined}[t] a \\ b \end{multlined}",
                r"\begin{gathered} a \\ b \end{gathered}",
            ),
            (
                r"\begin{lgathered} a \end{lgathered} \begin{rgathered} b \end{rgathered}",
                r"\begin{gathered} a \end{gathered} \begin{gathered} b \end{gathered}",
            ),
            (
                r"\begin{cases*} a & if $x$ \\ b & or \end{cases*}",
                r"\begin{cases} a & \text{if $x$} \\ b & \text{or} \end{cases}",
            ),
            (
                r"\begin{dcases*} a & if \end{dcases*} \begin{rcases*} a & if \end{rcases*}",
                r"\begin{dcases} a & \text{if} \end{dcases} \begin{rcases} a & \text{if} \end{rcases}",
            ),
            (
                r"\begin{psmallmatrix} a \end{psmallmatrix} \begin{bsmallmatrix} a \end{bsmallmatrix} \begin{Bsmallmatrix} a \end{Bsmallmatrix} \begin{vsmallmatrix} a \end{vsmallmatrix} \begin{Vsmallmatrix} a \end{Vsmallmatrix}",
                r"\left(\begin{smallmatrix} a \end{smallmatrix}\right) \left[\begin{smallmatrix} a \end{smallmatrix}\right] \left\{\begin{smallmatrix} a \end{smallmatrix}\right\} \left|\begin{smallmatrix} a \end{smallmatrix}\right| \left\|\begin{smallmatrix} a \end{smallmatrix}\right\|",
            ),
            (
                r"\begin{displaymath} a \end{displaymath} \begin{math} b \end{math}",
                "a b",
            ),
            (
                r"\left\llbracket x \right\rrbracket \bigl\llbracket x \bigr\rrbracket \Bigl\llbracket x \Bigr\rrbracket",
                r"\left[\!\left[ x \right]\!\right] \bigl[\!\bigl[ x \bigr]\!\bigr] \Bigl[\!\Bigl[ x \Bigr]\!\Bigr]",
            ),
            // TeX's own way with what is given no braces, and with columns.
            (
                r"\hat\mathbf{x}_\operatorname{max}^\sqrt{2}",
                r"\hat{\mathbf{x}}_{\operatorname{max}}^{\sqrt{2}}",
            ),
            (
                r"\begin{array}[t]{*{2}{r}@{\quad}p{2cm}} \multicolumn{2}{c}{a} & b \end{array}",
                r"\begin{array}{rrl} a & & b \end{array}",
            ),
            (
                r"\textcolor{blue!50}{x} \textcolor{our-hue}{y}",
                r"\textcolor{blue}{x} y",
            ),
            (
                r"\begin{equation} a \end{equation}",
                r"\begin{equation*} a \end{equation*}",
            ),
            (
                r"\begin{align} a &= b \end{align}",
                r"\begin{align*} a &= b \end{align*}",
            ),
            (
                r"\begin{alignat}{1} a &= b \end{alignat}",
                r"\begin{alignat*}{1} a &= b \end{alignat*}",
            ),
            (
                r"\begin{gather} a \\ b \end{gather}",
                r"\begin{gather*} a \\ b \end{gather*}",
            ),
            (
                r"\begin{flalign} a &= b \end{flalign}",
                r"\begin{flalign*} a &= b \end{flalign*}",
            ),
            (
                r"\begin{multline} a \\ b \end{multline}",
                r"\begin{multline*} a \\ b \end{multline*}",
            ),
            (
                r"\begin{eqnarray} a &=& b \end{eqnarray}",
                r"\begin{eqnarray*} a &=& b \end{eqnarray*}",
            ),
            // Which line it stands on was drawn in it.
            (
                r"\begin{aligned}[t] a &= b \end{aligned}",
                r"\begin{aligned} a &= b \end{aligned}",
            ),
            (
                r"\begin{array}[b]{@{}l@{}} a \end{array}",
                r"\begin{array}{l} a \end{array}",
            ),
            (r"\mathbbm{1}_A + \mathds 1", r"\mathbb{1}_A + 𝟙"),
            // Signs in words.
            (r"\text{a_b & 1 #1}", r"\text{a\_b \& 1 \#1}"),
            (
                r"\textbf{a_{b}} + \mbox{$x_1$ ok}",
                r"\textbf{a\_{b}} + \text{$x_1$ ok}",
            ),
        ];
        for (tex, means) in same {
            let (set, meant) = (on_its_own(tex), on_its_own(means));
            assert!(set == meant, "{tex} is not {means}:\n{set:?}\n{meant:?}");
        }
        // A mean value's integral is one struck through, no other sign's.
        let mean = r"\fint_A f";
        assert_ne!(on_its_own(mean).ink, on_its_own(r"\int_A f").ink);
        let tried = |name: &str| {
            let all = same.iter().flat_map(|(tex, means)| [*tex, *means]);
            all.chain([mean]).any(|tex| tex.contains(name))
        };
        let named = terms::COMMANDS
            .iter()
            .chain(terms::SAME)
            .map(|(name, _)| name);
        for command in named.chain(terms::SILENT) {
            assert!(tried(command), "{command}");
        }
        for (written, _) in terms::WHOLE {
            assert!(tried(written), "{written}");
        }
        for (name, ..) in terms::ENVIRONMENTS {
            assert!(tried(&format!("\\begin{{{name}}}")), "{name}");
        }
        // An indicator function's 1 is no number.
        assert_ne!(on_its_own(r"\mathbb{1}").ink, on_its_own("1").ink);
        // A limit is under its operator where it has the room for it, and
        // beside it in a line.
        let tex = r"\mathop{\mathrm{argmin}}_x f";
        let in_line = formula_piece(&Formula::new(tex, true)).expect("set");
        assert!(on_its_own(tex).depth > 1.5 * in_line.depth);
        // A name nobody has given a meaning stays as it is written.
        for unknown in [r"\ourown{x}", r"\eqref{a}", r"\E[x]"] {
            assert_eq!(math_piece(unknown), None, "{unknown}");
        }
    }

    /// Each accent Typst has, as the page of a Typst file writes it
    /// (`clew_core::typst`).
    #[test]
    fn the_accents_of_typst_are_set() {
        use clew_core::passages::page::{Alone, Much};
        let accents = [
            "grave",
            "acute",
            "hat",
            "tilde",
            "macron",
            "dash",
            "breve",
            "dot",
            "dot.double",
            "dot.triple",
            "dot.quad",
            "diaer",
            "circle",
            "acute.double",
            "caron",
            "arrow",
            "arrow.r",
            "arrow.l",
            "arrow.l.r",
            "harpoon",
            "harpoon.lt",
            "overline",
            "underline",
        ];
        for accent in accents {
            let source = format!("${accent}(x)$");
            let made = clew_core::typst::Commands::of([]);
            let page = clew_core::typst::page(&source, &made, &Alone, Much::All);
            let [formula] = page.formulas() else {
                panic!("{accent}: {page:?}");
            };
            assert!(formula.tex.ends_with("{x}"), "{accent}: {}", formula.tex);
            assert!(nodes(&formula.tex).is_some(), "{accent}: {}", formula.tex);
        }
    }

    /// A formula's number is no part of it, but for the end of the line it
    /// stands on, as each of its lines' is. None is given one it does not ask
    /// for; and in a line of text, where there is no end, it is after it.
    #[test]
    fn a_formulas_number_stands_apart() {
        isolated();
        let apart = |tex: &str, plain: &str| {
            let (mut piece, plain) = (on_its_own(tex), on_its_own(plain));
            let number = piece.number.take();
            let number = number.unwrap_or_else(|| panic!("no number: {tex}"));
            assert!(number.width > 0.5 && !number.ink.is_empty(), "{tex}");
            let of = |piece: &MathPiece| (piece.width, piece.height, piece.depth);
            assert_eq!(of(&piece), of(&plain), "{tex}");
            (piece, plain, *number)
        };
        for tex in [r"a = b \tag{1}", r"a = b \tag*{(1)}", r"a \tag{1} = b"] {
            let (piece, plain, number) = apart(tex, "a = b");
            assert_eq!(piece.ink, plain.ink, "{tex}");
            assert_eq!(number, on_its_own(r"\text{(1)}"), "{tex}");
        }
        // Two lines': as tall as they are, each on its own.
        let lines = |one: &str, two: &str| {
            format!(r"\begin{{align}} a &= b {one} \\ c &= \frac{{d}}{{e}} {two} \end{{align}}")
        };
        let plain = lines("", "");
        let (piece, _, number) = apart(&lines(r"\tag{1}", r"\tag{2}"), &plain);
        assert_eq!((piece.height, piece.depth), (number.height, number.depth));
        let (_, _, one) = apart(&lines("", r"\tag{2}"), &plain);
        assert!(number.ink.len() > one.ink.len(), "{number:?}");
        for none in [
            r"\begin{equation} a \end{equation}",
            r"\begin{align} a &= b \\ c &= d \nonumber \end{align}",
            r"\begin{gather} a \\ b \end{gather}",
        ] {
            assert_eq!(on_its_own(none).number, None, "{none}");
        }
        let in_line = |tex: &str| formula_piece(&Formula::new(tex, true)).expect("set");
        let (piece, plain) = (in_line(r"a = b \tag{1}"), in_line("a = b"));
        assert_eq!(piece.number, None);
        assert!(piece.width > plain.width + 1.5, "{} wide", piece.width);
    }

    /// What a formula asks to be drawn has a measure: a dashed line beside a
    /// column miles tall is millions of dashes, and was made of them.
    #[test]
    fn a_drawing_past_all_measure_is_refused() {
        isolated();
        let tex = r"\begin{array}{c:c} \rule{1em}{30000000em} & a \end{array}";
        let nodes = ratex_parser::parse(tex).expect("TeX");
        assert!(laid_out(&nodes).is_none());
        assert_eq!(math_piece(tex), None);
    }

    /// A batch is all there once it is done, each item under its key, and
    /// one that is not TeX costs only itself — nor does one that brings the
    /// batch down, which is then done one by one.
    #[test]
    fn a_batch_is_typeset_whole_and_outlives_a_bad_item() {
        let batch = || vec![(1, "x".to_string()), (2, r"\frac{".into()), (3, "y".into())];
        let drawn = |pieces: Pieces| -> Vec<(u64, bool)> {
            pieces
                .into_iter()
                .map(|(key, piece)| (key, piece.is_some()))
                .collect()
        };
        let expected = [(1, true), (2, false), (3, true)];
        assert_eq!(drawn(math_pieces_guarded(batch())), expected);
        let panics = Typesetting::start(batch(), |tex| {
            assert!(!tex.contains("frac"), "a renderer's panic");
            math_piece(tex)
        });
        assert_eq!(drawn(panics.finish()), expected);
        // Not waited for, it is still under way, and whole when it is.
        let slow = Typesetting::start(batch(), |tex| {
            std::thread::sleep(Duration::from_millis(200));
            math_piece(tex)
        });
        let Err(slow) = slow.within(Duration::from_millis(1)) else {
            panic!("done in a millisecond");
        };
        assert_eq!(drawn(slow.finish()), expected);
    }

    /// Source a renderer rejects comes back as `None` — the caller shows a
    /// failure placeholder — never as a panic or an empty SVG.
    #[test]
    fn unparseable_sources_are_none() {
        isolated();
        assert_eq!(math_piece(r"\frac{1}{"), None, "an unclosed group");
        assert_eq!(math_piece(r"\notacommand{x}"), None, "an unknown command");
        assert_eq!(mermaid_svg("this is not a diagram"), None);
    }

    /// Sources past the size or nesting limits never reach a renderer: deep
    /// nesting is what recurses deepest, and overflowing the stack aborts the
    /// process. Ordinary sources are untouched by the limits.
    #[test]
    fn oversized_or_deeply_nested_sources_are_refused() {
        isolated();
        let deep_tex = format!("{}x{}", "{".repeat(100_000), "}".repeat(100_000));
        assert_eq!(math_piece(&deep_tex), None);
        assert_eq!(math_piece(&"x+".repeat(MAX_TEX_BYTES)), None);
        let nested = format!("{}x{}", "\\left(".repeat(8), "\\right)".repeat(8));
        assert!(math_piece(&nested).is_some(), "ordinary nesting renders");
        let bare = r"\hat".repeat(3_000);
        assert_eq!(math_piece(&format!("{bare} x")), None);
        // Escaped braces are text, not nesting.
        assert_eq!(bracket_depth(r"\{\{\{ a \}\}\}"), 0);
        assert_eq!(bracket_depth("f(g[h{x}])"), 3);

        let mut deep_graph = String::from("flowchart LR\n");
        for i in 0..MAX_MERMAID_DEPTH + 1 {
            deep_graph.push_str(&format!("subgraph s{i}\n"));
        }
        deep_graph.push_str("A --> B\n");
        for _ in 0..MAX_MERMAID_DEPTH + 1 {
            deep_graph.push_str("end\n");
        }
        assert_eq!(subgraph_depth(&deep_graph), MAX_MERMAID_DEPTH + 1);
        assert_eq!(mermaid_svg(&deep_graph), None);
        assert_eq!(
            mermaid_svg(&format!("flowchart LR\n{}", "A --> B\n".repeat(20_000))),
            None
        );
    }

    /// The guarded runner returns what the render returns, contains a panic,
    /// gives up on a render past its deadline (without waiting for it), and
    /// runs on a stack far deeper than a spawned thread's default.
    #[test]
    fn guarded_renders_contain_panics_hangs_and_deep_recursion() {
        isolated();
        // What returns and what panics are not timed here — the hang below
        // is — so their deadline is one no scheduling decides. A panic's
        // report waits on its hook, which with RUST_BACKTRACE set resolves a
        // backtrace against the whole test binary, under the lock every
        // other test's backtrace takes too. With a 5 s deadline this failed
        // once under the full suite, which only a time-out can do: the
        // closure panics with a `&str`, and its thread reports by sending.
        let ample = Duration::from_secs(120);
        assert_eq!(run_guarded(1 << 20, ample, || 7), Guarded::Done(7));
        assert_eq!(
            run_guarded(1 << 20, ample, || -> u8 { panic!("bad diagram") }),
            Guarded::Crashed("bad diagram".into())
        );
        let started = std::time::Instant::now();
        let hung = run_guarded(1 << 20, Duration::from_millis(100), || {
            std::thread::sleep(Duration::from_secs(30));
        });
        assert_eq!(hung, Guarded::TimedOut);
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "did not wait it out"
        );

        // ~5k frames of >1 KiB: past a default 2 MiB thread stack, well
        // inside the guarded one.
        fn deep(n: usize) -> usize {
            let frame = std::hint::black_box([n as u8; 1024]);
            if n == 0 {
                frame[0] as usize
            } else {
                deep(n - 1) + frame[n % 1024] as usize
            }
        }
        assert!(matches!(
            run_guarded(RENDER_STACK_BYTES, Duration::from_secs(30), || deep(5_000)),
            Guarded::Done(_)
        ));
        // The per-unit entry point draws. Not against the render deadline:
        // the diagram renderer measures text behind one lock for the whole
        // process, and its first use loads every system font — on a Windows
        // runner busy with the rest of the suite that has taken longer than
        // the deadline, which is no fault of what is tested here. The
        // deadline is tested above.
        let patient = Duration::from_secs(600);
        let mermaid = render_guarded_within("flowchart LR\n A --> B", patient);
        assert!(matches!(mermaid, Guarded::Done(Some(_))), "{mermaid:?}");
    }

    #[test]
    fn mermaid_renders_raw_then_recolors() {
        isolated();
        let svg = mermaid_svg("flowchart LR\n A[Start] --> B[End]").expect("valid mermaid renders");
        assert!(svg.contains("<svg"));
        // Raw output keeps the slate palette (theme-independent, cached as-is).
        let themed = recolor_mermaid(&svg);
        // Recoloring maps the slate node fill onto a theme target.
        assert!(!themed.contains("#F8FAFC"));
        assert!(themed.contains("#2d323c") || themed.contains("#eef0f3"));
    }

    /// What words are written on changes with them: none of the palette's own
    /// light grounds is left under words drawn light.
    #[test]
    fn every_ground_under_words_follows_the_theme() {
        isolated();
        let svg = |src: &str| mermaid_svg(src).expect("renders");
        for (src, ground) in [
            ("flowchart LR\n subgraph G\n A --> B\n end", "#F1F5F9"),
            (
                "sequenceDiagram\n A->>B: hi\n Note over A,B: kept",
                "#FFF7ED",
            ),
            (
                "stateDiagram-v2\n state Busy {\n Read --> Write\n }",
                "hsl(210.0000000000, 40.0000000000%, 94.0392150879%)",
            ),
            (
                "stateDiagram-v2\n state Busy {\n Read --> Write\n }",
                "hsl(210.0000000000, 28.0000000000%, 100.0000000000%)",
            ),
            ("gitGraph\n commit", "#000021"),
        ] {
            let svg = svg(src);
            assert!(svg.contains(ground), "{ground} is drawn no more: {svg}");
            crate::theme::set_light(false);
            assert!(!recolor_mermaid(&svg).contains(ground), "{ground} is left");
        }
    }

    /// Every formula of the pages of a folder's LaTeX and Typst files, set:
    /// how many are not, and why. `FORMULAS_DIR`; `FORMULAS_SHOW` how many of
    /// each reason to print.
    #[test]
    #[ignore = "reads a folder named by FORMULAS_DIR"]
    fn formulas_of_a_real_folder() {
        use clew_core::passages::page::{Alone, Much};
        use std::collections::BTreeMap;
        let Ok(dir) = std::env::var("FORMULAS_DIR") else {
            return;
        };
        let show: usize = std::env::var("FORMULAS_SHOW").map_or(3, |n| n.parse().unwrap());
        let mut sources = Vec::new();
        let mut folders = vec![std::path::PathBuf::from(dir)];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if entry.file_type().unwrap().is_dir() {
                    folders.push(path);
                } else if let Ok(source) = std::fs::read_to_string(&path) {
                    sources.push((path, source));
                }
            }
        }
        sources.sort();
        let of = |ends: &'static [&'static str]| {
            let sources = &sources;
            sources.iter().filter(move |(path, _)| {
                path.extension()
                    .is_some_and(|e| ends.contains(&e.to_str().unwrap_or("")))
            })
        };
        let tex = clew_core::latex::Commands::of(
            of(&["tex", "sty", "cls"]).map(|(_, source)| source.as_str()),
        );
        let typst = clew_core::typst::Commands::of(of(&["typ"]).map(|(_, s)| s.as_str()));
        let pages = of(&["tex"])
            .map(|(_, s)| clew_core::latex::page(s, &tex, &Alone, Much::All))
            .chain(of(&["typ"]).map(|(_, s)| clew_core::typst::page(s, &typst, &Alone, Much::All)));
        let mut seen = std::collections::HashSet::new();
        let (mut all, mut refused) = (0, BTreeMap::<String, Vec<String>>::new());
        let begun = std::time::Instant::now();
        for page in pages {
            for formula in page.formulas() {
                if !seen.insert((formula.tex.clone(), formula.inline)) {
                    continue;
                }
                all += 1;
                if formula_piece(&Formula::new(&formula.tex, formula.inline)).is_some() {
                    continue;
                }
                let why = match ratex_parser::parse(&terms::known(&formula.tex)) {
                    Err(error) => format!("{error}"),
                    Ok(_) => "not laid out".to_string(),
                };
                let digits = |c: char| c.is_ascii_digit();
                let why = why.replace(digits, "");
                refused.entry(why).or_default().push(formula.tex.clone());
            }
        }
        let bad: usize = refused.values().map(Vec::len).sum();
        println!("{all} formulas, {bad} not set, {:?}", begun.elapsed());
        let mut refused: Vec<(String, Vec<String>)> = refused.into_iter().collect();
        refused.sort_by_key(|(_, all)| std::cmp::Reverse(all.len()));
        for (why, all) in refused.iter().take(60) {
            println!("{:5}  {why}", all.len());
            for one in all.iter().take(show) {
                println!("          {}", one.chars().take(220).collect::<String>());
            }
        }
    }
}
