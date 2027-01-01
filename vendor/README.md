# Vendored crates

Third-party crates clew builds from this directory instead of crates.io,
through `[patch.crates-io]` in the root `Cargo.toml`. Each is the published
release, cut down to what a build needs (its `Cargo.toml` without the test and
bench targets, its `src/` and its license files), plus a fix of clew's. Each
fix is marked `clew patch` in the source. Three have no release on crates.io
and are dependencies by their paths instead: tree-sitter-antt,
tree-sitter-blood and tree-sitter-rattle, below.

## cosmic-text 0.15.0

The text shaper under iced 0.14. `ShapeLine::build` (`src/shape.rs`) asserted
that every bidi paragraph of a line has the first one's direction. A line
holds several paragraphs when it contains a paragraph separator other than CR
and LF (U+001C, U+001D, U+001E, U+0085, U+2029), and their directions differ
when, for example, a Hebrew or Arabic word follows one — so a file name, a line
of code, a commit message or a model's answer holding one panicked the UI
thread and closed every window. The patch analyses such a line again with the
first paragraph's direction for all of them. The same assert is still present
upstream (0.19.0); when iced moves to a release that no longer has it, delete
this copy and the patch entry.

A second patch sets the tracking text is shaped with where none is asked
for (`letter_spacing` in `src/shape.rs`): -0.004 em, the design's
`letter-spacing` (-0.048 px at the sizes Clew's text is read at). As a
browser does, the text of a control (a button, an input) is left in the
face's own spacing, and the design's titles are tracked -0.01 em. iced 0.14
has no way to ask for tracking, so Clew asks for these by a stretch its
faces do not come in — semi-expanded for a control's, semi-condensed for a
title's (`fonts::in_control`, `fonts::titled`) — and the patch matches such
text to the face of the normal width (`Attrs::matches` in `src/attrs.rs`).
When iced has a way to ask for tracking, ask for it there and drop this
patch.

A third patch sets a line's text in its line box as a browser does
(`LayoutRunIter::next` in `src/buffer.rs`): the face's ascent and descent
each rounded to a whole pixel, the leading above them floored to one, and
the baseline of a line box that falls at a part of a pixel (in a paragraph
of 21.59375 px lines) rounded to a whole one, where cosmic-text centred
the exact ascent and descent — a part of a pixel
off from the design's text in every line, and in each line of a paragraph
by a different part. A line laid out the face's `normal` height
(`ts::Face::normal`) then has its baseline exactly its rounded ascent down.
With it, the place a glyph is drawn at is rounded to a device pixel rather
than truncated (`LayoutGlyph::physical` in `src/layout.rs`): iced adds the
line's baseline to it rounded, and text whose box falls at a part of a
pixel was drawn a device pixel above where a browser draws it.
cosmic-text centres a line the same way up to 0.19.0; drop these patches
with the others when iced moves to a release that sets a line as a browser
does.

A fourth patch breaks Korean lines between words (`ShapeLine::build` in
`src/shape.rs`), as Korean is set and as CSS's `word-break: keep-all` sets
it: UAX #14, which cosmic-text follows, allows a break before every Hangul
syllable, so a Korean label wrapped in the middle of a word. Break points
inside a run of Hangul and the letters and digits written against it are
dropped; Chinese and Japanese, written without spaces, still break between
characters. The i18n test `korean_lines_break_between_words` keeps it.
Upstream cosmic-text has no such option up to 0.19.0; keep this patch (or
an equivalent setting, if one arrives) when the others are dropped.

A fifth patch shapes every run with tabular figures (`tnum`) unless its
attributes ask otherwise (`shape_fallback` in `src/shape.rs`): Inter's
digits are of different widths, so a count, a progress figure, a timer or
the caret's line and column grew and shrank as its digits changed, and
moved what stood beside it. iced 0.14 has no way to ask for a font feature;
when it has, ask for `tnum` there and drop this patch.

A sixth patch sets a word that asks for two faces in both (`ShapeWord::build`
in `src/shape.rs`, `AttrsList::is_in_one_face` in `src/attrs.rs`). The release
shapes a word of plain ASCII in one go, in the face its first letter asks for:
code in brackets, `(total)`, was set in the words' own face, and the full stop
after code or after bold in theirs. The patch takes that way only where one
face is asked for throughout, and else the one other words go, letter by
letter. The UI test `a_word_in_two_faces_is_set_in_both` keeps it. When a
release looks at a word's attributes first, drop this patch with the others.

A seventh patch has a glyph's hitbox where the glyph is on a line made taller
by another on it (`ShapeLine::layout_to_buffer` in `src/shape.rs`): in the
middle of the line, as its own line's height is, where it was at the line's
top. iced draws by it what stands behind a span or along it — the chip under
code, the line under a link — and beside a tall formula they were above their
words. `LayoutGlyph::physical` (`src/layout.rs`) leaves it out of where the
glyph itself is drawn, which was right. The UI test
`a_line_along_words_goes_on_through_their_formulas` keeps it. When a release
places the hitbox, drop this patch with the others.

An eighth patch keeps no more than 64 visual lines for the next text laid out
(`MOST_VISUAL_LINES` in `src/shape.rs`). The release keeps as many as one
paragraph was ever broken into, and goes through all of them whenever any
text is laid out: a long paragraph measured once in next to no width, as a
table's columns are, made every later redraw of the window three to four
times slower. When a release keeps fewer, or clears only those it uses, drop
this patch with the others.

A ninth patch sets a full-width mark after Latin letters in the Chinese face
(`shape_run` in `src/shape.rs`). A mark (`，`, `（`) is of no script of its own,
and the release looks for a face by the scripts in the word alone: the comma of
`000858.SZ，` or of a file's name came from whichever face had one, narrower
and higher than the next one in the same line. The UI test
`a_wide_comma_is_the_chinese_faces` keeps it. When a release looks at what the
marks are used with, drop this patch with the others.

A tenth patch slants what is asked for in italics where the face found for it
has none (`slanted` and `is_upright` in `src/shape.rs`). Inter and the Chinese
face come upright only, and the release set italics in them as they are: what
a page emphasises read as its plain words. Such a glyph is asked for with
`CacheKeyFlags::FAKE_ITALIC`, which the renderers slant; a face with an italic
of its own (the code's) is left as it is. The UI test
`italics_are_slanted_where_the_face_has_none` keeps it. When a release slants
an upright face asked for in italics, or Clew ships an italic of Inter, drop
this patch with the others.

An eleventh patch sets letters over their line or under it (`raised` in
`src/shape.rs`): half an em up, or a quarter of one down, for HTML's `<sup>`
and `<sub>` and for a footnote's number. iced 0.14 has no way to ask for a
baseline of a span's own, so Clew asks by a stretch its faces do not come in,
as it does for tracking — extra-expanded for high, extra-condensed for low
(`markdown::HIGH_STRETCH` and `LOW_STRETCH` in the vendored `iced_widget`) —
and the patch matches such text to the face of the normal width
(`Attrs::matches` in `src/attrs.rs`). The UI test
`words_set_high_and_low_are_raised_and_lowered` keeps it. When iced has a way
to raise a span, ask for it there and drop this patch.

## iced_wgpu 0.14.0

iced 0.14's GPU renderer. On Windows it presents to a window's own swap
chain, which Windows composites opaque whatever its alpha, so a window
whose corners Clew leaves clear for the design's rounded ones showed them
black, and Clew left the rounding to Windows 11, at its own radius. wgpu
can present through a DirectComposition visual instead, which Windows
composites by its alpha, but only for an instance made to (DX12's
`Dx12SwapchainKind::DxgiFromVisual`), and iced makes its instance with
wgpu's defaults. The patch (`src/window/compositor.rs`) lets Clew ask,
before the renderer is made: `present_through_visual` has every compositor
requested after it make its instance for DX12 alone, presenting through a
visual, where its settings include DX12, and `visual_presentation_available`
says whether such a compositor gets the adapter and the device it asks for
(and `WGPU_BACKEND`, if set, names DX12): it asks for them as the
compositor will, through the same descriptor, for iced not to fall back to
drawing in software, which a window presenting through a visual does not
show. Such a compositor takes premultiplied alpha, which is
what iced draws and the only alpha a visual's swap chain takes, where iced
prefers the straight kind. `app::corners` (in Clew) decides it once at
start; the window is made for it by the patched `iced_winit` below. When iced
lets an application choose how wgpu presents, ask for it there and drop this
patch.

A second patch uploads a picture given as pixels (`Handle::Rgba`) of up to
8 MB as it is drawn (`upload_raster` in `src/image/cache.rs`). iced does so
below 2 MB and hands a larger one to a thread, drawing nothing in its place
until it has arrived: a GIF larger than 700 pixels a side blinked at every
frame, or had to be made smaller, and blurred, to play (`ui::film`). A full HD
frame takes a millisecond or two. A picture iced decodes itself is handed
over as before. When iced keeps a picture's last frame on screen until the
next is there, or lets the limit be set, drop this patch.

A third patch gives the GPU an SVG's colours as they are (`Cache::upload` in
`src/image/vector.rs`). iced hands over what resvg draws, each colour already
multiplied by how opaque its pixel is, and blends it multiplying again: half
red over white came out 191, 127, 127 where it is 255, 127, 127, and every
soft edge of a picture, a badge or an icon had a dark rim. An SVG drawn in one
colour (`Svg::color`) was right and is as it was. When iced blends an SVG as a
browser does, drop this patch.

A fourth patch draws an SVG on as many of the screen's pixels as it was
rasterized at, from a whole one (`on_whole_pixels` in `src/image/mod.rs`). iced
rasterizes it at its size rounded up and rounds each edge of where it is drawn
on its own: one of no whole number of pixels was as often drawn on one fewer
than it has, and lost the row and the column in its middle — a formula's
strokes were broken there. A half is rounded up, as iced rounds a quad's and a
text's, not to the even pixel, which set a picture a pixel off what it stands
beside on every other row. The UI test
`a_vector_picture_is_drawn_pixel_for_pixel` keeps it. When iced draws an SVG
pixel for pixel, drop this patch; with all four gone, delete this copy and the
patch entry.

The release ships no license file; its manifest declares MIT, and `LICENSE` is
iced's.

## iced_widget 0.14.2

iced 0.14's widgets. A scrollable's scroller was its share of the bar long
and never less than 2 px (`Scrollbars::new` in `src/scrollable.rs`): in a
list a hundred times its room — the Glossary of a large project, a long
file's outline — it was a dot, hard to see and harder to take hold of. The
patch keeps it at least 24 px long, or half its bar where the bar is
shorter than twice that (`scroller_length`), and places it by how far of
the way the list is scrolled (`scroller_offset`), so that it still ends
where its bar does when the list is at its end; a scroller longer than
that is where and as long as it was. Dragging needs no change: iced
reads the place dragged to off the scroller's own bounds. The UI test
`a_long_lists_scroller_keeps_a_length` keeps it. The release's `assets/`
are left out, nothing in `src/` reading them. The release ships no
license file; its manifest declares MIT, and `LICENSE` is iced's. When
iced lets an application set a scroller's least length, set it there and
drop this patch.

A second patch is to the markdown parser (`parse_with` in
`src/markdown.rs`). iced made the words before an image in a line part of
the image's alternative text, which is shown nowhere: a README titled
`# Tea ![build](…)` had no title. They are a heading or a paragraph of
their own, before the image. And an image says whether it begins a line
(`Item::Image::begins_line`): iced gives a paragraph's images one after
another with nothing between two paragraphs', and Clew drew them all in
one row. The test `words_before_a_picture_are_kept_and_each_paragraph_is_a_line`
(`src/editor/mddoc.rs`) keeps it. When iced lays an image out in its line,
drop this patch.

A third patch has a link in a rich text under the cursor only where its words
are (`Rich::update` in `src/text/rich.rs`). iced asks the paragraph which span
is nearest, so the empty room beside a line that ends in a link — one broken
there, or a centred one, on both sides — was the link's: the cursor a button's
over nothing, the link underlined, and a press opened it. And from one link
straight to the next the underline follows. The UI test
`a_link_is_where_its_words_are` keeps it. With it, a hovered link is underlined
whole, in one line, where code, bold or a formula among its words makes it
several spans (`Rich::hovered_link`): iced underlined the span under the
cursor alone. And a line under words or through them is placed from the middle
of where the words are, not from the top of their line, which a formula may
make taller. The UI test `a_line_along_words_goes_on_through_their_formulas`
keeps both. When iced looks at where a span is and at its whole link, drop
this patch.

A fourth patch lets a markdown table's cells be read (`Row::cells` in
`src/markdown.rs`), as its columns' headers can be: a viewer may draw a table
of its own, and had nothing to fill it with. Clew's is iced's, scrolled under
the thin bar its code blocks have (`table` in `src/ui/explain_view.rs`). When
the field is public, drop this patch.

A fifth patch has the markdown parser read code written by its indent alone,
four spaces with no fence round it. iced passed its start by and not its end:
an empty block was drawn, and the code's own lines began the paragraph after
it. The test `code_is_told_by_its_indent_alone` (`src/editor/mddoc.rs`) keeps
it. When iced reads both kinds, drop this patch.

A sixth patch ends a text field's placeholder in an ellipsis where the field
is narrower than it (`fit_placeholder` in `src/text_input.rs`). iced drew it on
to the field's edge, and it ended there in the middle of a letter. The UI test
`a_fields_prompt_ends_in_an_ellipsis` keeps it. When iced cuts it so, drop this
patch.

A seventh patch has the markdown parser read what GitHub reads past
CommonMark (`parse_with`, `Span::view` and `linked` in `src/markdown.rs`). A
quote that names its kind (`> [!NOTE]`) is an `Item::Alert` of that kind,
which a viewer draws through `Viewer::alert` — as a quote, where it has no way
of its own. An address written bare (`https://…`, `www.…`) is a link
(`bare_links`), ended where GitHub ends one, and no later than a Chinese,
Japanese or Korean letter written against it. And words between two of the
private characters of `set_apart` are set apart: washed
(`Style::mark_background`), underlined, or set high or low by a stretch the
text shaper reads (`HIGH_STRETCH`, `LOW_STRETCH`; cosmic-text's eleventh
patch). That is how Clew's page reader passes HTML's `<mark>`, `<u>`, `<sup>`
and `<sub>` through markdown, which has no words for them. With it, what is
emphasised keeps the weight of the words round it, where iced set it at the
normal one. The tests `a_quote_that_names_its_kind_is_a_note`,
`an_address_written_bare_is_a_link` and `what_html_sets_apart_is_set_apart`
(`src/editor/mddoc.rs`) keep it. When iced's parser reads these, drop this
patch; with all seven gone, delete this copy and the patch entry.

## iced_winit 0.14.1

iced 0.14's windowing. winit makes a transparent window on Windows with
the surface GDI draws to (a redirection surface) and asks Windows to show
it by its alpha; nothing draws to it, and Windows showed it white over the
pixels a window presenting through a DirectComposition visual (the patched
`iced_wgpu` above) leaves clear — read off the screen on CI's Windows,
where the same window made without one showed them clear. The patch
(`window_attributes` in `src/conversion.rs`) makes every transparent
window on Windows without one (winit's `with_no_redirection_bitmap`): it
shows only what is presented through a visual, and Clew makes a window
transparent there only when it presents so (`app::corners`). A second patch
(`typed_text`, same file) gives a key pressed with Ctrl (but not AltGr, which
Windows reports as Ctrl+Alt) or the logo key no text: winit gives the text
with every modifier applied, and on X11 Ctrl+= and Ctrl+0 came as "=" and
"0", which a focused text input typed while the chord zoomed. Its manifest
allows the `deprecated` lint, whose warnings (a method of `futures` the
release calls) were capped while it came from crates.io. The release
ships no license file; its manifest declares MIT, and `LICENSE` is iced's.
When iced lets an application ask for this, ask for it there and delete
this copy and the patch entry.

## tree-sitter-antt (anthropics/rattle at 3237c14)

The grammar of AnTT, the language Rattle's specifications and proofs are
written in, which has no release on crates.io: the grammar Anthropic keeps
for editors in the language's own repository
(<https://github.com/anthropics/rattle>, `antt/editors/tree-sitter`), at
commit `3237c1496bb7566637d2bacf51c67d8c984d4e56` (17 December 2026).
`grammar.js`, `src/scanner.c` and the two queries are that folder's files,
byte for byte; `words.json` is the list of the language's words the grammar
reads (`antt/tools/words/words.json` there); `LICENSE` is the repository's
Apache-2.0 license and `NOTICE` its notice. The repository leaves out the
parser generated from the grammar: `src/parser.c` and `src/tree_sitter/` are
what tree-sitter 0.27.3 generates from those files, unchanged. The manifest,
the build script and `src/lib.rs` are clew's, as tree-sitter-blood's are.
`clew-core` depends on it by its path, lays its own highlight patterns over
the grammar's and writes its own outline query (`clew_core::antt`).

The parser reads 38,166 of the repository's 38,217 `.antt` files whole (30
December 2026); the others are all under `antt/mathlib/`, in folders named
`Instances`. To take a newer grammar, copy the same files from a later
commit, run `tree-sitter generate` where `grammar.js` finds `words.json`
(in the repository, its own folder), copy `src/parser.c` and
`src/tree_sitter/` back, and write the commit here and in `Cargo.toml`. When
the grammar is released on crates.io with a binding for
`tree-sitter-language`, depend on that and delete this copy.

## tree-sitter-blood (anomalyco/tree-sitter-blood at 5386830)

The grammar of Blood (<https://blood-lang.org>), which has no release on
crates.io: the parser its authors generate from the grammar in the language's
own repository and publish for editors, at commit
`53868306130cb4039580b2d12bf9d57684f93ab8` (22 December 2026). `src/parser.c`,
`src/scanner.c`, `src/tree_sitter/` and the two queries are that commit's
files, byte for byte, and `LICENSE` is its MIT license. The manifest, the
build script and `src/lib.rs` are clew's: they expose the grammar as a
`tree_sitter_language::LanguageFn`, as every other grammar crate does, and
compile the parser as the Lean one's is compiled. `clew-core` depends on it by
its path. Clew lays its own highlight patterns over the grammar's
(`clew_core::blood`), and writes its own outline query: the published one
names captures as another editor does.

The language is younger than its grammar: code written since may use a form
this parser does not know, which it reads as an error and goes on after (2% of
the files of the language's own repository on 29 December 2026, a `let assert`
among them). To take a newer parser, copy the same files from a later commit
of that repository and write the commit here and in `Cargo.toml`. When the
grammar is released on crates.io with a binding for `tree-sitter-language`,
depend on that and delete this copy.

## tree-sitter-lean4 0.3.0

The Lean 4 grammar. The release's binding depends on `tree-sitter = "0.25"`,
and `tree-sitter` declares `links = "tree-sitter"`, so it cannot share a build
with clew's 0.26: the crate could not be used at all. This copy exposes the
grammar as a `tree_sitter_language::LanguageFn` (`src/lib.rs`), as every other
grammar crate does, and its build script compiles the generated parser the
release ships without the release's fallback of running the `tree-sitter` CLI
to generate one, and — with MSVC — as UTF-8 (`/utf-8`), so that a node named
`λ` is spelled as the queries spell it on Windows too. It adds the highlight query of the grammar's repository
(`queries/highlights.scm`), which the release does not ship, cut to the node
types of this release and with clew's capture names. The release ships no
license file; its manifest declares MIT, and `LICENSE` is that of the grammar
it continues, Julian Berman's tree-sitter-lean. When a release depends on
`tree-sitter-language` and ships its queries, delete this copy and the patch
entry.

A second patch widens the letters a name is made of
(`sym_identifier_character_set_1` and `_2` in `src/parser.c`, and their
lengths where the lexer reads them) to Lean's own: Greek and Coptic, every
letter-like symbol (U+2100–U+214F), the mathematical script and
double-struck letters (`𝒪`, `𝕜`), and after a name's first letter its
subscripts (`h₁`, `Group₂`, `xᵢ`). The release took a handful of these, and
a name with a subscript was an error. When a release reads Lean's names
whole, drop this patch with the rest.

## tree-sitter-rattle (fakhrul62/tree-sitter-rattle at c1c87bf)

The grammar of Rattle (<https://github.com/anthropics/rattle>), which has no
release on crates.io. Rattle's own repository keeps a tree-sitter grammar for
AnTT and none for Rattle; this is a community one,
<https://github.com/fakhrul62/tree-sitter-rattle> at commit
`c1c87bfe826f9f6d242028bce6e6a68f31dcd6e8` (20 December 2026), which extends
tree-sitter-rust's grammar with what Rattle adds — contracts, ghost code,
levels, `prove` — so a `.rt` file has Rust's nodes wherever it is written as
Rust is, and clew's rules for Rust read it. `grammar.js`, `rust/grammar.js`,
`src/parser.c`, `src/scanner.c`, `src/tree_sitter/` and the two queries are
that commit's files, byte for byte; `LICENSE` is its Apache-2.0 license,
`NOTICE` its notice, and `rust/LICENSE` the MIT license of tree-sitter-rust,
which it is built on. The manifest, the build script and `src/lib.rs` are
clew's, as tree-sitter-blood's are. `clew-core` depends on it by its path and
lays one pattern of its own over the grammar's (`clew_core::rattle`).

Of the three community parsers there were on 30 December 2026 it read the
most of Rattle's repository whole: 7,632 of its 7,643 `.rt` files (nine of
the others are tests of what must not parse; two use forms tree-sitter-rust
does not read either). To take a newer parser, copy the same files from a
later commit and write the commit here and in `Cargo.toml`. When a grammar
for Rattle is released on crates.io with a binding for
`tree-sitter-language`, depend on that and delete this copy.

## tree-sitter-scss 1.0.0

The SCSS grammar. Its build script passed `-Wno-unused-parameter`
unconditionally: a GCC/Clang flag that MSVC's cl.exe reads as its own `/W`
option with an invalid argument (error D8021), so the grammar — and with it
clew — could not be built for Windows, on either architecture. The patch asks
cc for the flag only where the compiler takes it (`flag_if_supported`, as the
other grammars do) and compiles as UTF-8 under MSVC, as the vendored
tree-sitter-yaml above does. The binding is the release's, kept at
`src/lib.rs` beside the parser rather than under `bindings/rust/`, without
its tests; the grammar sources the parser is generated from (`grammar.js`,
`src/grammar.json`) are left out. The release ships no license file; its
manifest declares MIT, and `LICENSE` is the tree-sitter-grammars MIT text.
When a release builds under MSVC, delete this copy and the patch entry.

## tree-sitter-yaml 0.7.2

The YAML grammar. Its scanner writes what it is inside of into a buffer of
1,024 bytes after every token, and checked for room before a level of four
bytes rather than for the four (`serialize` in `src/scanner.c`): at the 254th
level it wrote past the end, and tree-sitter aborts the process for that. A
file of nothing but `- - - -` closed every window, coloured or read as data.
The patch keeps no more levels than fit; what is nested deeper is read with
errors. It also keeps rows and columns in 32 bits where the release had 16:
past its 32,767th line a file — a large `pnpm-lock.yaml` — was one error from
its first. The tests `yaml_nested_past_what_its_grammar_keeps_is_survived` and
`yaml_of_more_lines_than_its_grammar_counted_is_read`
(`crates/clew-core/src/conftree.rs`) keep both. The release's node types, its
other schemas and the sources the parser is generated from are left out. When
a release bounds that write and counts in 32 bits, delete this copy and the
patch entry.
