# Vendored crates

Third-party crates clew builds from this directory instead of crates.io,
through `[patch.crates-io]` in the root `Cargo.toml`. Each is the published
release, cut down to what a build needs (its `Cargo.toml` without the test and
bench targets, its `src/` and its license files), plus a fix of clew's. Each
fix is marked `clew patch` in the source.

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
browser does, drop this patch; with all three gone, delete this copy and the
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
drop this patch; with both gone, delete this copy and the patch entry.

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
