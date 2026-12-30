//! Language registry and tree-sitter based syntax highlighting.
//!
//! [`Lang`] is the single source of truth for which languages clew
//! understands. Every per-language table in clew-core — grammar, queries, file
//! extensions, fence tags, doc-comment style, visibility rules, import model,
//! call-site walk, builtins, test detection — is an exhaustive `match` over it,
//! so adding a language is a compile error in every table that forgot it
//! instead of a silent "no support" at run time. The `&str` keys (`"rust"`,
//! `"tsx"`, …) stay the currency of the wire and of every `&str`-keyed API;
//! [`Lang::from_key`] converts at that boundary.
//!
//! Highlighting output is a list of lines, each line a list of
//! `(text, style index)` spans. The style index points into
//! [`HIGHLIGHT_NAMES`]; mapping an index to a color is the client's job (the
//! theme lives on the GUI side), so this crate stays GUI-free and the same
//! tokenizer runs in the client and in the headless server.

use std::path::Path;
use std::sync::OnceLock;

use tree_sitter::{Language, Parser, Query, Tree};
use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

/// Capture names recognized by the highlighter. Index = style id.
pub const HIGHLIGHT_NAMES: &[&str] = &[
    "attribute",
    "comment",
    "constant",
    "constant.builtin",
    "constructor",
    "embedded",
    "escape",
    "function",
    "function.builtin",
    "function.method",
    "keyword",
    "label",
    "module",
    "number",
    "operator",
    "property",
    "punctuation",
    "punctuation.bracket",
    "punctuation.delimiter",
    "punctuation.special",
    "string",
    "string.escape",
    "string.special",
    "tag",
    "type",
    "type.builtin",
    "variable",
    "variable.builtin",
    "variable.parameter",
    // Appended, so the indices above — the style ids on the wire — stay.
    "function.definition",
    "function.macro",
];

/// The styles that mark literal text — strings, comments and escapes — where
/// brackets and identifiers are not code. `embedded` is deliberately absent: it
/// is the CODE inside a string (a template substitution), and the highlighter
/// reports the innermost style per span, so a `${…}` body is judged by its own
/// tokens rather than by the string around it.
const LITERAL_STYLES: &[&str] = &[
    "comment",
    "escape",
    "string",
    "string.escape",
    "string.special",
];

/// One source line as a list of `(text, style index)` spans.
///
/// This is the protocol's wire type for a highlighted line — the tokenizer
/// produces exactly what the client renders and the server transmits, with no
/// conversion in between.
pub use clew_protocol::HlLine;

/// Declares [`Lang`], its key table and [`Lang::ALL`] from ONE list, so the
/// enum, the keys and the iteration order can never disagree.
macro_rules! languages {
    ($($variant:ident => $key:literal,)*) => {
        /// A language clew understands. See the module docs for why every
        /// per-language table matches on this exhaustively.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Lang {
            $(#[doc = concat!("Key `", $key, "`.")] $variant,)*
        }

        impl Lang {
            /// Every language, in declaration order: `ALL[l as usize] == l`.
            pub const ALL: &'static [Lang] = &[$(Lang::$variant,)*];

            /// The stable string key (`"rust"`, `"tsx"`, …) used on the wire,
            /// in persisted caches and by every `&str`-keyed API.
            pub const fn key(self) -> &'static str {
                match self {
                    $(Lang::$variant => $key,)*
                }
            }
        }
    };
}

languages! {
    Rust => "rust",
    Python => "python",
    JavaScript => "javascript",
    TypeScript => "typescript",
    Tsx => "tsx",
    Go => "go",
    Dart => "dart",
    C => "c",
    Cpp => "cpp",
    Java => "java",
    Json => "json",
    Bash => "bash",
    Yaml => "yaml",
    Toml => "toml",
    Html => "html",
    Css => "css",
    Zig => "zig",
    Sql => "sql",
    Lean => "lean",
    Php => "php",
    Ruby => "ruby",
    CSharp => "csharp",
    Erlang => "erlang",
    Haskell => "haskell",
    Vue => "vue",
    Svelte => "svelte",
    Astro => "astro",
    Scss => "scss",
    Less => "less",
    Kotlin => "kotlin",
    Scala => "scala",
    Elixir => "elixir",
    Dafny => "dafny",
    Solidity => "solidity",
    Lua => "lua",
    Swift => "swift",
    Latex => "latex",
    Bibtex => "bibtex",
    Typst => "typst",
    Blood => "blood",
    Rattle => "rattle",
    Antt => "antt",
}

/// How many languages there are; sizes the per-language caches below.
const LANG_COUNT: usize = Lang::ALL.len();

/// Languages whose code links into one program, so a bare call written in one
/// can reach a definition written in another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    /// JavaScript, TypeScript and TSX share one module system.
    Ecma,
    /// C and C++ link together (and `.h` headers are read as either).
    CLike,
    /// Java, Kotlin and Scala compile to one JVM program, each calling the
    /// others' classes and methods.
    Jvm,
    /// A Rattle crate's code is in `.rt` files and, where it has no
    /// contracts, in `.rs` files of the Rust dialect: one crate, each
    /// calling the other's functions.
    Rattle,
    /// Everything else only reaches its own language.
    Alone(Lang),
}

impl Lang {
    /// The language for a key, or `None` for a key clew does not know.
    pub fn from_key(key: &str) -> Option<Lang> {
        Lang::ALL.iter().copied().find(|l| l.key() == key)
    }

    /// The language to PARSE `source` with when a caller names `key`.
    ///
    /// Identical to [`Lang::from_key`] except for C: C++ headers are routinely
    /// named `.h`, which [`detect`] can only call C, and parsing C++ with the C
    /// grammar loses every class, namespace and template (and highlights
    /// `class` as an identifier). A `"c"` source that uses syntax only C++ has
    /// is therefore handled as C++ — whatever its extension, since the key
    /// alone cannot tell a `.h` from a `.c`. The check reads only syntax that
    /// real C does not write (see [`looks_like_cpp`] for the contrived
    /// exceptions), so C that uses `class`, `namespace`, `template` or
    /// `public` as ordinary identifiers or labels stays C.
    ///
    /// Likewise a `"json"` source written as YAML — a tool's configuration
    /// file that takes either (`.eslintrc`, `.prettierrc`) — is YAML. And a
    /// `.cls` file that is a class of another kind (Apex's, Visual Basic's)
    /// is no LaTeX, nor any language of Clew's.
    pub fn for_source(key: &str, source: &str) -> Option<Lang> {
        let lang = Lang::from_key(key)?;
        Some(match lang {
            Lang::C if looks_like_cpp(source) => Lang::Cpp,
            Lang::Json if looks_like_yaml(source) => Lang::Yaml,
            Lang::Latex if is_another_class(source) => return None,
            lang => lang,
        })
    }

    /// Whether code of this language is written as Rust is: Rust itself, and
    /// Rattle, whose grammar is Rust's with what Rattle adds. What Clew reads
    /// of Rust by what is written — an item's attributes, a `use` path, what
    /// an `impl` gives to what — it reads of both.
    pub const fn is_rust_like(self) -> bool {
        matches!(self, Lang::Rust | Lang::Rattle)
    }

    /// Whether files of this language are documents — made of sections and
    /// statements that refer to each other by their labels — and not code:
    /// read by [`crate::passages`].
    pub const fn is_document(self) -> bool {
        matches!(self, Lang::Latex | Lang::Bibtex | Lang::Typst)
    }

    /// Human-readable name.
    pub const fn name(self) -> &'static str {
        match self {
            Lang::Rust => "Rust",
            Lang::Python => "Python",
            Lang::JavaScript => "JavaScript",
            Lang::TypeScript => "TypeScript",
            Lang::Tsx => "TSX",
            Lang::Go => "Go",
            Lang::Dart => "Dart",
            Lang::C => "C",
            Lang::Cpp => "C++",
            Lang::Java => "Java",
            Lang::Json => "JSON",
            Lang::Bash => "Shell",
            Lang::Yaml => "YAML",
            Lang::Toml => "TOML",
            Lang::Html => "HTML",
            Lang::Css => "CSS",
            Lang::Zig => "Zig",
            Lang::Sql => "SQL",
            Lang::Lean => "Lean",
            Lang::Php => "PHP",
            Lang::Ruby => "Ruby",
            Lang::CSharp => "C#",
            Lang::Erlang => "Erlang",
            Lang::Haskell => "Haskell",
            Lang::Vue => "Vue",
            Lang::Svelte => "Svelte",
            Lang::Astro => "Astro",
            Lang::Scss => "SCSS",
            Lang::Less => "Less",
            Lang::Kotlin => "Kotlin",
            Lang::Scala => "Scala",
            Lang::Elixir => "Elixir",
            Lang::Dafny => "Dafny",
            Lang::Blood => "Blood",
            Lang::Rattle => "Rattle",
            Lang::Antt => "AnTT",
            Lang::Solidity => "Solidity",
            Lang::Lua => "Lua",
            Lang::Swift => "Swift",
            Lang::Latex => "LaTeX",
            Lang::Bibtex => "BibTeX",
            Lang::Typst => "Typst",
        }
    }

    /// File extensions (lowercase, no dot) that select this language by path.
    /// A test pins that no extension is claimed twice.
    pub const fn extensions(self) -> &'static [&'static str] {
        match self {
            Lang::Rust => &["rs"],
            Lang::Python => &["py", "pyi"],
            Lang::JavaScript => &["js", "mjs", "cjs", "jsx"],
            Lang::TypeScript => &["ts", "mts", "cts"],
            Lang::Tsx => &["tsx"],
            Lang::Go => &["go"],
            Lang::Dart => &["dart"],
            Lang::C => &["c", "h"],
            Lang::Cpp => &["cc", "cpp", "cxx", "hpp", "hh", "hxx", "ipp"],
            Lang::Java => &["java"],
            Lang::Json => &["json", "jsonc", "json5"],
            Lang::Bash => &["sh", "bash", "zsh"],
            Lang::Yaml => &["yml", "yaml"],
            Lang::Toml => &["toml"],
            Lang::Html => &["html", "htm"],
            Lang::Css => &["css"],
            Lang::Zig => &["zig"],
            Lang::Sql => &["sql", "pgsql"],
            Lang::Lean => &["lean"],
            Lang::Php => &["php", "phtml", "php8", "php7"],
            Lang::Ruby => &["rb", "rake", "gemspec", "ru", "rbi"],
            Lang::CSharp => &["cs", "csx"],
            Lang::Erlang => &["erl", "hrl", "escript", "app.src"],
            Lang::Haskell => &["hs", "hs-boot"],
            Lang::Vue => &["vue"],
            Lang::Svelte => &["svelte"],
            Lang::Astro => &["astro"],
            Lang::Scss => &["scss"],
            Lang::Less => &["less"],
            Lang::Kotlin => &["kt", "kts"],
            // sbt's build definitions are Scala, and Mill's.
            Lang::Scala => &["scala", "sc", "sbt", "mill"],
            Lang::Elixir => &["ex", "exs"],
            Lang::Dafny => &["dfy"],
            Lang::Blood => &["blood"],
            Lang::Rattle => &["rt"],
            // (Not the kernel's own format, `.core.antt`: [`detect`].)
            Lang::Antt => &["antt"],
            Lang::Solidity => &["sol"],
            // A LuaRocks package description is a Lua script of assignments.
            Lang::Lua => &["lua", "rockspec"],
            Lang::Swift => &["swift"],
            // A `.bbl` is the bibliography BibTeX writes out, which a paper
            // may be sent with in place of its `.bib`.
            Lang::Latex => &[
                "tex", "ltx", "latex", "sty", "cls", "clo", "dtx", "ins", "bbx", "cbx", "lbx",
                "tikz", "bbl",
            ],
            Lang::Bibtex => &["bib"],
            Lang::Typst => &["typ"],
        }
    }

    /// Whole file names (no extension to go by) that select this language.
    pub const fn file_names(self) -> &'static [&'static str] {
        match self {
            Lang::Ruby => &[
                "Gemfile",
                "Rakefile",
                "Guardfile",
                "Podfile",
                "Vagrantfile",
                "Fastfile",
                "Brewfile",
                "Capfile",
                "Dangerfile",
            ],
            Lang::Erlang => &["rebar.config", "sys.config"],
            // luacheck's and busted's settings, Lua tables a script returns.
            Lang::Lua => &[".luacheckrc", ".busted"],
            // The JavaScript tools' configuration files without an
            // extension: JSON, or YAML for some (`.eslintrc`, `.prettierrc`,
            // `.stylelintrc`), which [`Lang::for_source`] tells by reading.
            Lang::Json => &[
                ".babelrc",
                ".swcrc",
                ".jshintrc",
                ".eslintrc",
                ".prettierrc",
                ".stylelintrc",
                ".postcssrc",
                ".lintstagedrc",
                ".nycrc",
                ".mocharc",
            ],
            _ => &[],
        }
    }

    /// Markdown fence tags (lowercase) that name this language besides its key
    /// — the aliases LLMs actually emit.
    const fn fence_aliases(self) -> &'static [&'static str] {
        match self {
            Lang::Rust => &["rs"],
            Lang::Python => &["py"],
            Lang::JavaScript => &["js", "jsx", "mjs", "cjs", "javascriptreact", "node"],
            Lang::TypeScript => &["ts", "mts", "cts"],
            Lang::Tsx => &["typescriptreact"],
            Lang::Go => &["golang"],
            Lang::Dart => &[],
            Lang::C => &["h"],
            Lang::Cpp => &["c++", "cxx"],
            Lang::Java => &[],
            Lang::Json => &["jsonc"],
            Lang::Bash => &["sh", "shell", "zsh", "console"],
            Lang::Yaml => &["yml"],
            Lang::Toml => &[],
            Lang::Html => &["htm", "xhtml"],
            Lang::Css => &["postcss"],
            Lang::Zig => &[],
            Lang::Sql => &[
                "postgresql",
                "postgres",
                "pgsql",
                "plpgsql",
                "mysql",
                "sqlite",
                "tsql",
                "plsql",
            ],
            Lang::Lean => &["lean4"],
            Lang::Php => &[],
            Lang::Ruby => &["rb"],
            Lang::CSharp => &["cs", "c#", "c-sharp"],
            Lang::Erlang => &["erl"],
            Lang::Haskell => &["hs"],
            Lang::Vue => &[],
            Lang::Svelte => &[],
            Lang::Astro => &[],
            Lang::Scss => &[],
            Lang::Less => &[],
            Lang::Kotlin => &["kt", "kts"],
            Lang::Scala => &["sc"],
            Lang::Elixir => &["ex", "exs", "iex"],
            Lang::Dafny => &["dfy"],
            Lang::Blood => &[],
            Lang::Rattle => &["rt"],
            Lang::Antt => &[],
            Lang::Solidity => &["sol"],
            Lang::Lua => &[],
            Lang::Swift => &[],
            Lang::Latex => &["tex"],
            Lang::Bibtex => &["bib", "biblatex"],
            Lang::Typst => &["typ", "typc"],
        }
    }

    /// The tree-sitter grammar. LaTeX and BibTeX are read by code of Clew's
    /// own ([`crate::latex`]), with none: what they have here is another
    /// language's, of which every tree is an empty one ([`parse`]).
    pub fn grammar(self) -> Language {
        use tree_sitter_typescript as ts;
        match self {
            Lang::Rust => tree_sitter_rust::LANGUAGE.into(),
            Lang::Python => tree_sitter_python::LANGUAGE.into(),
            Lang::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Lang::TypeScript => ts::LANGUAGE_TYPESCRIPT.into(),
            Lang::Tsx => ts::LANGUAGE_TSX.into(),
            Lang::Go => tree_sitter_go::LANGUAGE.into(),
            Lang::Dart => tree_sitter_dart_orchard::LANGUAGE.into(),
            Lang::C => tree_sitter_c::LANGUAGE.into(),
            Lang::Cpp => tree_sitter_cpp::LANGUAGE.into(),
            Lang::Java => tree_sitter_java::LANGUAGE.into(),
            Lang::Json => tree_sitter_json::LANGUAGE.into(),
            Lang::Bash => tree_sitter_bash::LANGUAGE.into(),
            Lang::Yaml => tree_sitter_yaml::LANGUAGE.into(),
            Lang::Toml => tree_sitter_toml_ng::LANGUAGE.into(),
            Lang::Html => tree_sitter_html::LANGUAGE.into(),
            Lang::Css => tree_sitter_css::LANGUAGE.into(),
            Lang::Zig => tree_sitter_zig::LANGUAGE.into(),
            Lang::Sql => tree_sitter_sequel::LANGUAGE.into(),
            Lang::Lean => tree_sitter_lean4::LANGUAGE.into(),
            Lang::Php => tree_sitter_php::LANGUAGE_PHP.into(),
            Lang::Ruby => tree_sitter_ruby::LANGUAGE.into(),
            Lang::CSharp => tree_sitter_c_sharp::LANGUAGE.into(),
            Lang::Erlang => tree_sitter_erlang::LANGUAGE.into(),
            Lang::Haskell => tree_sitter_haskell::LANGUAGE.into(),
            Lang::Vue => tree_sitter_vue_next::LANGUAGE.into(),
            Lang::Svelte => tree_sitter_svelte_ng::LANGUAGE.into(),
            // Astro's markup is HTML's; its frontmatter is highlighted as the
            // TypeScript it is (see `highlight_lines`).
            Lang::Astro => tree_sitter_html::LANGUAGE.into(),
            Lang::Scss => tree_sitter_scss::language(),
            Lang::Less => tree_sitter_less::language(),
            Lang::Kotlin => tree_sitter_kotlin_ng::LANGUAGE.into(),
            Lang::Scala => tree_sitter_scala::LANGUAGE.into(),
            Lang::Elixir => tree_sitter_elixir::LANGUAGE.into(),
            Lang::Dafny => tree_sitter_dafny::LANGUAGE.into(),
            Lang::Blood => tree_sitter_blood::LANGUAGE.into(),
            Lang::Rattle => tree_sitter_rattle::LANGUAGE.into(),
            Lang::Antt => tree_sitter_antt::LANGUAGE.into(),
            Lang::Solidity => tree_sitter_solidity::LANGUAGE.into(),
            Lang::Lua => tree_sitter_lua::LANGUAGE.into(),
            Lang::Swift => tree_sitter_swift::LANGUAGE.into(),
            Lang::Latex | Lang::Bibtex => tree_sitter_json::LANGUAGE.into(),
            Lang::Typst => tree_sitter_typst::LANGUAGE.into(),
        }
    }

    /// The highlight query, as the parts it is assembled from, BASE FIRST.
    ///
    /// Several grammars ship only the delta over the language they extend:
    /// tree-sitter-typescript's query is a 35-line add-on to JavaScript's (no
    /// strings, comments, numbers or most keywords of its own), and
    /// tree-sitter-cpp's is an add-on to C's. Used alone, a `.ts` or `.cpp`
    /// file rendered its strings and comments as plain code — and because
    /// [`style_is_literal`] drives the bracket matcher and the occurrence
    /// highlighter, brackets inside those strings were matched as code. The
    /// order follows each grammar's own `tree-sitter.json`: in
    /// tree-sitter-highlight the LAST pattern matching a node wins, so the
    /// dialect's query comes after the query it refines.
    fn highlight_parts(self) -> &'static [&'static str] {
        use tree_sitter_javascript as js;
        use tree_sitter_typescript as ts;
        match self {
            Lang::Rust => &[tree_sitter_rust::HIGHLIGHTS_QUERY, RUST_REFINEMENTS],
            Lang::Python => &[tree_sitter_python::HIGHLIGHTS_QUERY, PYTHON_REFINEMENTS],
            Lang::JavaScript => &[js::HIGHLIGHT_QUERY, js::JSX_HIGHLIGHT_QUERY],
            Lang::TypeScript => &[js::HIGHLIGHT_QUERY, ts::HIGHLIGHTS_QUERY],
            Lang::Tsx => &[
                js::HIGHLIGHT_QUERY,
                js::JSX_HIGHLIGHT_QUERY,
                ts::HIGHLIGHTS_QUERY,
            ],
            Lang::Go => &[tree_sitter_go::HIGHLIGHTS_QUERY],
            Lang::Dart => &[tree_sitter_dart_orchard::HIGHLIGHTS_QUERY],
            Lang::C => &[tree_sitter_c::HIGHLIGHT_QUERY, C_LITERAL_OVERRIDES],
            Lang::Cpp => &[
                tree_sitter_c::HIGHLIGHT_QUERY,
                tree_sitter_cpp::HIGHLIGHT_QUERY,
                C_LITERAL_OVERRIDES,
            ],
            Lang::Java => &[tree_sitter_java::HIGHLIGHTS_QUERY],
            Lang::Json => &[tree_sitter_json::HIGHLIGHTS_QUERY],
            Lang::Bash => &[tree_sitter_bash::HIGHLIGHT_QUERY],
            Lang::Yaml => &[tree_sitter_yaml::HIGHLIGHTS_QUERY],
            Lang::Toml => &[tree_sitter_toml_ng::HIGHLIGHTS_QUERY],
            Lang::Html => &[tree_sitter_html::HIGHLIGHTS_QUERY],
            Lang::Css => &[tree_sitter_css::HIGHLIGHTS_QUERY],
            Lang::Zig => &[tree_sitter_zig::HIGHLIGHTS_QUERY],
            Lang::Sql => &[
                tree_sitter_sequel::HIGHLIGHTS_QUERY,
                SQL_HIGHLIGHT_OVERRIDES,
            ],
            Lang::Lean => &[tree_sitter_lean4::HIGHLIGHTS_QUERY],
            Lang::Php => &[tree_sitter_php::HIGHLIGHTS_QUERY],
            Lang::Ruby => &[tree_sitter_ruby::HIGHLIGHTS_QUERY],
            Lang::CSharp => &[tree_sitter_c_sharp::HIGHLIGHTS_QUERY],
            Lang::Erlang => &[tree_sitter_erlang::HIGHLIGHTS_QUERY],
            Lang::Haskell => &[tree_sitter_haskell::HIGHLIGHTS_QUERY],
            Lang::Vue => &[MARKUP_HIGHLIGHTS, VUE_HIGHLIGHTS],
            Lang::Svelte => &[MARKUP_HIGHLIGHTS, SVELTE_HIGHLIGHTS],
            Lang::Astro => &[tree_sitter_html::HIGHLIGHTS_QUERY],
            Lang::Scss => &[
                tree_sitter_css::HIGHLIGHTS_QUERY,
                tree_sitter_scss::HIGHLIGHTS_QUERY,
                SCSS_REFINEMENTS,
            ],
            Lang::Less => &[
                tree_sitter_css::HIGHLIGHTS_QUERY,
                tree_sitter_less::HIGHLIGHTS_QUERY,
                LESS_REFINEMENTS,
            ],
            // The grammar's crate ships no query of its own.
            Lang::Kotlin => &[KOTLIN_HIGHLIGHTS],
            Lang::Scala => &[tree_sitter_scala::HIGHLIGHTS_QUERY],
            Lang::Elixir => &[tree_sitter_elixir::HIGHLIGHTS_QUERY],
            // The grammar's crate keeps its query out of its library.
            Lang::Dafny => &[DAFNY_HIGHLIGHTS],
            // The grammar's own query, between a ground for plain names and
            // what Clew's styles call its parts ([`crate::blood`]).
            Lang::Blood => &[
                crate::blood::HIGHLIGHTS_GROUND,
                tree_sitter_blood::HIGHLIGHTS_QUERY,
                crate::blood::HIGHLIGHTS,
            ],
            // The grammar's own query is tree-sitter-rust's and then what
            // Rattle adds to it: refined as Rust's is, then by what Clew's
            // styles call a contract's parts ([`crate::rattle`]).
            Lang::Rattle => &[
                tree_sitter_rattle::HIGHLIGHTS_QUERY,
                RUST_REFINEMENTS,
                crate::rattle::HIGHLIGHTS,
            ],
            // The grammar's own query names its captures as Neovim does,
            // and goes by a name's spelling alone.
            Lang::Antt => &[crate::antt::HIGHLIGHTS],
            // The crate's query names captures of its own (`@repeat`,
            // `@include`) and misses what calls and declarations are.
            Lang::Solidity => &[crate::solidity::HIGHLIGHTS],
            // The grammar's own query names captures as Neovim does
            // (`@conditional`, `@method.call`): one written for Clew's.
            Lang::Lua => &[crate::lua::HIGHLIGHTS],
            // The grammar's own query is written in Neovim's capture names,
            // most of which no style of Clew's matches.
            Lang::Swift => &[SWIFT_HIGHLIGHTS],
            // Drawn by [`crate::latex`].
            Lang::Latex | Lang::Bibtex => &[],
            // The crate's query names captures as Helix does (`@markup.heading`).
            Lang::Typst => &[crate::typst::HIGHLIGHTS],
        }
    }

    /// Capture names of this language's highlight query that are not clew's,
    /// and the style each stands for (see [`SQL_CAPTURE_NAMES`]).
    fn capture_names(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Lang::Sql => SQL_CAPTURE_NAMES,
            Lang::Haskell => HASKELL_CAPTURE_NAMES,
            Lang::Scala => SCALA_CAPTURE_NAMES,
            Lang::Php
            | Lang::Ruby
            | Lang::CSharp
            | Lang::Erlang
            | Lang::Kotlin
            | Lang::Elixir
            | Lang::Dafny
            | Lang::Blood
            | Lang::Rattle
            | Lang::Antt
            | Lang::Solidity
            | Lang::Lua
            | Lang::Swift
            | Lang::Latex
            | Lang::Bibtex
            | Lang::Typst => &[],
            Lang::Rust
            | Lang::Python
            | Lang::JavaScript
            | Lang::TypeScript
            | Lang::Tsx
            | Lang::Go
            | Lang::Dart
            | Lang::C
            | Lang::Cpp
            | Lang::Java
            | Lang::Json
            | Lang::Bash
            | Lang::Yaml
            | Lang::Toml
            | Lang::Html
            | Lang::Css
            | Lang::Zig
            | Lang::Lean
            | Lang::Vue
            | Lang::Svelte
            | Lang::Astro
            | Lang::Scss
            | Lang::Less => &[],
        }
    }

    /// The injection query, as the parts it is assembled from: where code of
    /// another language sits in this one's — a `<script>` or `<style>` in a
    /// page, a component file's blocks, a template's expressions, CSS or HTML
    /// in a tagged template — each highlighted as that language
    /// ([`injected`] names it).
    fn injection_parts(self) -> &'static [&'static str] {
        match self {
            Lang::Html => &[HTML_SCRIPT, HTML_BLOCKS],
            Lang::Astro => &[ASTRO_SCRIPT, HTML_BLOCKS],
            Lang::Vue => &[HTML_SCRIPT, HTML_BLOCKS, VUE_INJECTIONS],
            Lang::Svelte => &[HTML_SCRIPT, HTML_BLOCKS, SVELTE_INJECTIONS],
            Lang::JavaScript | Lang::TypeScript | Lang::Tsx => &[ECMA_INJECTIONS],
            Lang::Typst => &[tree_sitter_typst::INJECTIONS_QUERY],
            // A clause's text is AnTT, and a macro's body Rattle.
            Lang::Rattle => &[tree_sitter_rattle::INJECTIONS_QUERY],
            Lang::Latex | Lang::Bibtex => &[],
            Lang::Rust
            | Lang::Python
            | Lang::Go
            | Lang::Dart
            | Lang::C
            | Lang::Cpp
            | Lang::Java
            | Lang::Json
            | Lang::Bash
            | Lang::Yaml
            | Lang::Toml
            | Lang::Css
            | Lang::Zig
            | Lang::Sql
            | Lang::Lean
            | Lang::Php
            | Lang::Ruby
            | Lang::CSharp
            | Lang::Erlang
            | Lang::Haskell
            | Lang::Scss
            | Lang::Less
            | Lang::Kotlin
            | Lang::Scala
            | Lang::Elixir
            | Lang::Dafny
            | Lang::Blood
            | Lang::Antt
            | Lang::Solidity
            | Lang::Lua
            | Lang::Swift => &[],
        }
    }

    /// The outline (tags) query, as the parts it is assembled from; empty for
    /// a language without an outline.
    fn tags_parts(self) -> &'static [&'static str] {
        match self {
            Lang::Rust => &[RUST_TAGS],
            Lang::Python => &[tree_sitter_python::TAGS_QUERY, PYTHON_EXTRA_TAGS],
            Lang::JavaScript => &[tree_sitter_javascript::TAGS_QUERY, JS_EXTRA_TAGS, ECMA_TAGS],
            // The crate's bundled TAGS_QUERY only captures declaration-file
            // constructs (function_signature, method_signature, interface, …),
            // so real .ts source (class/function/method/type) yields almost no
            // symbols. Use a source-oriented tags query instead.
            Lang::TypeScript | Lang::Tsx => &[TS_TAGS, ECMA_TAGS],
            Lang::Go => &[tree_sitter_go::TAGS_QUERY],
            Lang::Dart => &[
                tree_sitter_dart_orchard::TAGS_QUERY,
                DART_TEST_TAGS,
                DART_CONSTRUCTOR_TAGS,
            ],
            Lang::C => &[
                tree_sitter_c::TAGS_QUERY,
                C_MACRO_FUNCTION_TAGS,
                C_TYPE_TAGS,
            ],
            Lang::Cpp => &[
                tree_sitter_cpp::TAGS_QUERY,
                CPP_EXTRA_TAGS,
                C_MACRO_FUNCTION_TAGS,
                C_TYPE_TAGS,
            ],
            Lang::Java => &[tree_sitter_java::TAGS_QUERY, JAVA_EXTRA_TAGS],
            Lang::Sql => &[SQL_TAGS],
            Lang::Lean => &[LEAN_TAGS],
            Lang::Php => &[PHP_TAGS],
            Lang::Ruby => &[tree_sitter_ruby::TAGS_QUERY, RUBY_TEST_TAGS],
            Lang::CSharp => &[CSHARP_TAGS],
            Lang::Erlang => &[ERLANG_TAGS],
            Lang::Haskell => &[HASKELL_TAGS],
            Lang::Zig => &[ZIG_TAGS],
            Lang::Css => &[CSS_TAGS],
            Lang::Scss => &[CSS_TAGS, SCSS_TAGS],
            Lang::Less => &[CSS_TAGS, LESS_TAGS],
            Lang::Html => &[HTML_TAGS],
            Lang::Json => &[JSON_TAGS],
            Lang::Yaml => &[YAML_TAGS],
            Lang::Toml => &[TOML_TAGS],
            Lang::Kotlin => &[KOTLIN_TAGS],
            Lang::Scala => &[SCALA_TAGS],
            Lang::Elixir => &[ELIXIR_TAGS],
            Lang::Dafny => &[DAFNY_TAGS],
            Lang::Blood => &[crate::blood::TAGS],
            // (Rust's own: the grammar is Rust's with Rattle's additions.)
            Lang::Rattle => &[RUST_TAGS],
            Lang::Antt => &[crate::antt::TAGS],
            Lang::Solidity => &[crate::solidity::TAGS],
            Lang::Lua => &[crate::lua::TAGS],
            Lang::Swift => &[SWIFT_TAGS],
            Lang::Bash => &[BASH_TAGS],
            // A component file's outline is its script's ([`script_view`]),
            // a document's its passages ([`crate::passages`]).
            Lang::Vue | Lang::Svelte | Lang::Astro | Lang::Latex | Lang::Bibtex | Lang::Typst => {
                &[]
            }
        }
    }

    fn family(self) -> Family {
        match self {
            Lang::JavaScript
            | Lang::TypeScript
            | Lang::Tsx
            | Lang::Vue
            | Lang::Svelte
            | Lang::Astro => Family::Ecma,
            Lang::C | Lang::Cpp => Family::CLike,
            Lang::Java | Lang::Kotlin | Lang::Scala => Family::Jvm,
            Lang::Rust | Lang::Rattle => Family::Rattle,
            Lang::Python
            | Lang::Go
            | Lang::Dart
            | Lang::Json
            | Lang::Bash
            | Lang::Yaml
            | Lang::Toml
            | Lang::Html
            | Lang::Css
            | Lang::Zig
            | Lang::Sql
            | Lang::Lean
            | Lang::Php
            | Lang::Ruby
            | Lang::CSharp
            | Lang::Erlang
            | Lang::Haskell
            | Lang::Scss
            | Lang::Less
            | Lang::Elixir
            | Lang::Dafny
            | Lang::Blood
            | Lang::Antt
            | Lang::Solidity
            | Lang::Lua
            | Lang::Swift
            | Lang::Latex
            | Lang::Bibtex
            | Lang::Typst => Family::Alone(self),
        }
    }

    /// Whether a bare call written in `self` can name a definition written in
    /// `other`: the same language, or two that link into one program (a `.tsx`
    /// component calling a `.ts` helper, C++ calling a C function).
    pub fn shares_namespace_with(self, other: Lang) -> bool {
        self.family() == other.family()
    }

    /// The full outline query text, or `None` for a language without one.
    fn tags_text(self) -> Option<&'static str> {
        static TEXT: [OnceLock<String>; LANG_COUNT] = [const { OnceLock::new() }; LANG_COUNT];
        let parts = self.tags_parts();
        if parts.is_empty() {
            return None;
        }
        Some(TEXT[self as usize].get_or_init(|| parts.concat()).as_str())
    }
}

/// C's highlight query tags a character literal `@number`, which put the
/// bracket in `'{'` into the bracket matcher as code. Appended last so it wins
/// (see [`Lang::highlight_parts`]).
const C_LITERAL_OVERRIDES: &str = "\n(char_literal) @string\n";

/// tree-sitter-sequel's number patterns are written for Neovim's Lua matcher
/// (`%d`), which tree-sitter's regex reads as a literal `%d`: no literal ever
/// matched them, and every number was drawn as a string. Appended last so it
/// wins (see [`Lang::highlight_parts`]).
const SQL_HIGHLIGHT_OVERRIDES: &str = r#"
((literal) @number
  (#match? @number "^[-+]?[0-9]+$"))
((literal) @number
  (#match? @number "^[-+]?[0-9]*\\.[0-9]+$"))
"#;

/// What tree-sitter-python's own highlight query leaves out: the `type`
/// of a type alias statement (`type Vector = list[float]`, PEP 695) is
/// no keyword in its list, and was left plain beside a coloured `class`.
const PYTHON_REFINEMENTS: &str = r#"
(type_alias_statement "type" @keyword)
"#;

/// The capture names of tree-sitter-sequel's highlight query that are not
/// clew's, and the style each stands for (empty: none). A capture
/// tree-sitter-highlight does not know is not merely unstyled — the LAST
/// capture on a node wins, so the query's `(comment) @comment @spell` left
/// every comment uncoloured.
/// What Clew's palette tells apart in Rust and the grammar's query does not:
/// a function where it is defined (not where it is called), the module path
/// before a name (`std::path::` in `std::path::Path`), a macro, and an
/// attribute as one whole — its brackets and arguments in its own colour.
///
/// Attribute arguments nest (`cfg(all(unix, not(windows)))`); a query cannot
/// say "anywhere inside", so the depths are spelled out, four deep.
const RUST_REFINEMENTS: &str = r##"
(function_item name: (identifier) @function.definition)
(function_signature_item name: (identifier) @function.definition)

(macro_invocation macro: (identifier) @function.macro "!" @function.macro)
(macro_invocation
  macro: (scoped_identifier name: (identifier) @function.macro)
  "!" @function.macro)

((scoped_identifier path: (identifier) @module . "::" @module.separator)
 (#match? @module "^[a-z_]"))
((scoped_type_identifier path: (identifier) @module . "::" @module.separator)
 (#match? @module "^[a-z_]"))
((scoped_identifier path: (scoped_identifier name: (identifier) @module) . "::" @module.separator)
 (#match? @module "^[a-z_]"))
((scoped_type_identifier path: (scoped_identifier name: (identifier) @module) . "::" @module.separator)
 (#match? @module "^[a-z_]"))

;; tree-sitter-rust's own all-caps rule ends its pattern in a stray `'`
;; (`"^[A-Z][A-Z\\d_]+$'"`) and matches nothing: `const MAX`, `static
;; COUNT` and `Self::ORIGIN` were coloured as enum variants are.
((identifier) @constant
 (#match? @constant "^[A-Z][A-Z\\d_]+$"))

;; A loop label (`'outer: loop { break 'outer; }`) is a label, as a
;; lifetime's name is: its name was left plain.
(label (identifier) @label)

(attribute_item ["#" "[" "]"] @attribute)
(inner_attribute_item ["#" "!" "[" "]"] @attribute)
(attribute (identifier) @attribute)
(attribute (token_tree ["(" ")" "[" "]" "," "="] @attribute))
(attribute (token_tree (identifier) @attribute))
(attribute (token_tree (token_tree ["(" ")" "[" "]" "," "="] @attribute)))
(attribute (token_tree (token_tree (identifier) @attribute)))
(attribute (token_tree (token_tree (token_tree ["(" ")" "[" "]" "," "="] @attribute))))
(attribute (token_tree (token_tree (token_tree (identifier) @attribute))))
(attribute (token_tree (token_tree (token_tree (token_tree ["(" ")" "[" "]" "," "="] @attribute)))))
(attribute (token_tree (token_tree (token_tree (token_tree (identifier) @attribute)))))
"##;

const SQL_CAPTURE_NAMES: &[(&str, &str)] = &[
    ("boolean", "constant.builtin"),
    ("conditional", "keyword"),
    ("field", "property"),
    ("float", "number"),
    ("parameter", "variable.parameter"),
    ("spell", ""),
    ("storageclass", "keyword"),
    ("type.qualifier", "keyword"),
];

/// The capture names of tree-sitter-scala's highlight query that are not
/// clew's: it is written in Neovim's older names (`@parameter`,
/// `@namespace`, `@conditional`, `@method`), none of which matches a style.
const SCALA_CAPTURE_NAMES: &[(&str, &str)] = &[
    ("boolean", "constant.builtin"),
    ("conditional", "keyword"),
    ("exception", "keyword"),
    ("float", "number"),
    ("include", "keyword"),
    ("method", "function.method"),
    ("method.call", "function.method"),
    ("namespace", "module"),
    ("none", ""),
    ("parameter", "variable.parameter"),
    ("repeat", "keyword"),
    ("spell", ""),
    ("storageclass", "keyword"),
    ("type.qualifier", "keyword"),
];

/// Kotlin's highlights, for tree-sitter-kotlin-ng, whose crate ships none:
/// its keywords and literals; declarations, calls, types, annotations and
/// string templates. `true`, `false` and `null` are identifiers to the
/// grammar. Later patterns win (see [`Lang::highlight_parts`]).
const KOTLIN_HIGHLIGHTS: &str = r#"
(identifier) @variable

[
  "abstract" "actual" "annotation" "as" "as?" "by" "catch" "class" "companion"
  "const" "constructor" "crossinline" "data" "delegate" "do" "dynamic" "else"
  "enum" "expect" "external" "field" "file" "final" "finally" "for" "fun" "get"
  "if" "import" "in" "!in" "infix" "init" "inline" "inner" "interface"
  "internal" "is" "!is" "lateinit" "noinline" "object" "open" "operator" "out"
  "override" "package" "param" "private" "property" "protected" "public"
  "receiver" "return" "return@" "sealed" "set" "setparam" "super@" "suspend"
  "tailrec" "this@" "throw" "try" "typealias" "val" "value" "var" "vararg"
  "when" "where" "while"
] @keyword

[
  "!" "!!" "!=" "!==" "%" "%=" "&&" "*" "*=" "+" "++" "+=" "-" "--" "-=" "->"
  ".." "..<" "/" "/=" "<" "<=" "=" "==" "===" ">" ">=" "?:" "||" "::" "?."
] @operator

["(" ")" "[" "]" "{" "}"] @punctuation.bracket
["," "." ";" ":"] @punctuation.delimiter

((identifier) @constant.builtin
  (#any-of? @constant.builtin "true" "false" "null"))
(this_expression) @variable.builtin
(super_expression) @variable.builtin

(package_header (qualified_identifier) @module)
(import (qualified_identifier) @module)

(user_type (identifier) @type)
(class_declaration name: (identifier) @type)
(object_declaration name: (identifier) @type)
(companion_object name: (identifier) @type)
(type_alias type: (identifier) @type)
(enum_entry (identifier) @constant)

(function_declaration name: (identifier) @function.definition)
(call_expression . (identifier) @function)
(call_expression . (navigation_expression (identifier) @function.method .))
(navigation_expression . (_) (identifier) @property .)

(annotation) @attribute
(annotation (user_type (identifier) @attribute))
(annotation (constructor_invocation (user_type (identifier) @attribute)))
(label) @label

[(number_literal) (float_literal)] @number
[(string_literal) (multiline_string_literal) (character_literal)] @string
(string_content) @string
(escape_sequence) @string.escape
(interpolation) @embedded
(interpolation ["$" "${" "}"] @punctuation.special)

[(line_comment) (block_comment) (shebang)] @comment
"#;

/// The Kotlin outline: the package, classes (an interface, an enum by its
/// keyword), objects, functions, a class's or a file's properties (not a
/// function's local `val`s), type aliases and enum entries; and Kotest's
/// tests (`test("adds") { … }`, `should`, `it`) and their groups
/// (`context`, `describe`), each a block a call opens.
const KOTLIN_TAGS: &str = r#"
(package_header (qualified_identifier) @name) @definition.module
(class_declaration "interface" name: (identifier) @name) @definition.interface
(class_declaration
  (modifiers (class_modifier) @_modifier)
  name: (identifier) @name
  (#eq? @_modifier "enum")) @definition.enum
(class_declaration name: (identifier) @name) @definition.class
(object_declaration name: (identifier) @name) @definition.class
(companion_object name: (identifier) @name) @definition.class
(function_declaration name: (identifier) @name) @definition.function
(class_body (secondary_constructor "constructor" @name) @definition.method)
(class_body (anonymous_initializer "init" @name) @definition.method)
(class_body (property_declaration (variable_declaration (identifier) @name)) @definition.property)
(source_file (property_declaration (variable_declaration (identifier) @name)) @definition.property)
(type_alias type: (identifier) @name) @definition.type
(enum_class_body (enum_entry (identifier) @name) @definition.constant)
(call_expression
  (call_expression
    (identifier) @_fn
    (value_arguments . (value_argument (string_literal (string_content) @name))))
  (annotated_lambda)
  (#any-of? @_fn "test" "should" "it" "expect" "scenario")) @definition.test
(call_expression
  (call_expression
    (identifier) @_fn
    (value_arguments . (value_argument (string_literal (string_content) @name))))
  (annotated_lambda)
  (#any-of? @_fn "context" "describe" "feature")) @definition.suite
"#;

/// The Scala outline (2 and 3): packages, traits, enums and their cases,
/// classes, objects, functions (an abstract one too), a template's or a
/// file's `val`s and `var`s, givens and type definitions; and MUnit's and
/// ScalaTest's tests (`test("adds") { … }`, `it`, `property`) and their
/// groups (`describe`), ScalaTest's word and flat specs' (`"404s" in { … }`
/// in `"Routes" should { … }`, `"A Stack" should "pop" in { … }`), and a
/// suite's own test helpers' (cats-effect's `real("pure") { … }`, `ticked`):
/// a call of a name with a title and a block, in a class's body.
const SCALA_TAGS: &str = r#"
(package_clause name: (package_identifier) @name) @definition.module
(trait_definition name: (identifier) @name) @definition.interface
(enum_definition name: (identifier) @name) @definition.enum
(simple_enum_case name: (identifier) @name) @definition.constant
(full_enum_case name: (identifier) @name) @definition.constant
(class_definition name: (identifier) @name) @definition.class
(object_definition name: (identifier) @name) @definition.class
(function_definition name: (identifier) @name) @definition.function
(function_declaration name: (identifier) @name) @definition.function
(template_body (val_definition pattern: (identifier) @name) @definition.property)
(template_body (var_definition pattern: (identifier) @name) @definition.property)
(compilation_unit (val_definition pattern: (identifier) @name) @definition.property)
(template_body (val_declaration name: (identifier) @name) @definition.property)
(given_definition name: (identifier) @name) @definition.property
(type_definition name: (type_identifier) @name) @definition.type
(call_expression
  function: (call_expression
    function: (identifier) @_fn
    arguments: (arguments . (string) @name))
  arguments: (block)
  (#any-of? @_fn "test" "it" "property")) @definition.test
(call_expression
  function: (call_expression
    function: (identifier) @_fn
    arguments: (arguments . (string) @name))
  arguments: (block)
  (#eq? @_fn "describe")) @definition.suite
(template_body
  (call_expression
    function: (call_expression
      function: (identifier) @_fn
      arguments: (arguments . (string) @name))
    arguments: (block)
    (#not-match? @_fn "^(test|it|property|describe)$")) @definition.test)
(infix_expression
  left: (string) @name
  operator: (identifier) @_op
  right: (block)
  (#eq? @_op "in")) @definition.test
(infix_expression
  left: (infix_expression right: (string) @name)
  operator: (identifier) @_op
  right: (block)
  (#eq? @_op "in")) @definition.test
(infix_expression
  left: (string) @name
  operator: (identifier) @_op
  right: (block)
  (#any-of? @_op "should" "must" "when" "can" "which" "-")) @definition.suite
"#;

/// RSpec's examples (`it "adds" do`, `specify`, `scenario`; `test` of
/// Rails' and Minitest's spec style) and their groups (`describe Cart`,
/// `context "when empty"`), beside the grammar's own outline.
const RUBY_TEST_TAGS: &str = r#"
(call
  method: (identifier) @_fn
  arguments: (argument_list . (string (string_content) @name))
  block: [(do_block) (block)]
  (#any-of? @_fn "it" "specify" "example" "scenario" "test")) @definition.test
(call
  method: (identifier) @_fn
  arguments: (argument_list . [(string (string_content) @name) (constant) @name (scope_resolution) @name])
  block: [(do_block) (block)]
  (#any-of? @_fn "describe" "context" "feature")) @definition.suite
"#;

/// A Dart constructor written with no body — `CounterCubit() : super(0);`,
/// `const BlocProvider({…});`, `factory Cart.empty() = _EmptyCart;` — which
/// the grammar's outline leaves out: what `CounterCubit()` calls. So is an
/// operator (`bool operator ==(Object other)`), named by its operator, and
/// an extension type (`extension type OrderId(int value)`), a type as a
/// class is.
const DART_CONSTRUCTOR_TAGS: &str = r#"
(extension_type_declaration name: (identifier) @name) @definition.class
(declaration (constructor_signature name: (identifier) @name)) @definition.method
(declaration (constant_constructor_signature (identifier) @name)) @definition.method
(declaration (factory_constructor_signature (identifier) @name)) @definition.method
(declaration (redirecting_factory_constructor_signature (identifier) @name)) @definition.method
(method_signature (operator_signature (binary_operator) @name)) @definition.method
"#;

/// package:test's tests (`test('adds', () { … })`, Flutter's `testWidgets`)
/// and groups (`group`), beside the grammar's own outline.
const DART_TEST_TAGS: &str = r#"
(method_invocation
  function: (identifier) @_fn
  arguments: (argument_part (arguments . (argument (string_literal) @name)))
  (#any-of? @_fn "test" "testWidgets")) @definition.test
(method_invocation
  function: (identifier) @_fn
  arguments: (argument_part (arguments . (argument (string_literal) @name)))
  (#eq? @_fn "group")) @definition.suite
"#;

/// The Elixir outline: modules and protocols, a protocol's implementations
/// (`defimpl Priced, for: Order`, by the protocol's name), functions (each clause —
/// merged, see `outline::merge_clauses` — a guarded one and a zero-arity
/// one without parentheses too), macros and `@type`s; and ExUnit's tests
/// (`test "adds" do`, a property's) and `describe` groups. Every definition
/// is a call to the grammar: `def` names the function its first argument
/// calls.
const ELIXIR_TAGS: &str = r#"
(call
  target: (identifier) @_kw
  (arguments (alias) @name)
  (#any-of? @_kw "defmodule" "defprotocol")) @definition.module
(call
  target: (identifier) @_kw
  (arguments . (alias) @name)
  (#eq? @_kw "defimpl")) @definition.impl
(call
  target: (identifier) @_kw
  (arguments
    [
      (identifier) @name
      (call target: (identifier) @name)
      (binary_operator left: (call target: (identifier) @name) operator: "when")
    ])
  (#any-of? @_kw "def" "defp" "defdelegate" "defguard" "defguardp" "defn" "defnp")) @definition.function
(call
  target: (identifier) @_kw
  (arguments
    [
      (identifier) @name
      (call target: (identifier) @name)
      (binary_operator left: (call target: (identifier) @name) operator: "when")
    ])
  (#any-of? @_kw "defmacro" "defmacrop")) @definition.macro
(unary_operator
  operator: "@"
  operand: (call
    target: (identifier) @_attr
    (arguments
      (binary_operator
        left: [(call target: (identifier) @name) (identifier) @name]
        operator: "::")))
  (#any-of? @_attr "type" "typep" "opaque")) @definition.type
(call
  target: (identifier) @_kw
  (arguments . (string (quoted_content) @name))
  (do_block)
  (#any-of? @_kw "test" "property")) @definition.test
(call
  target: (identifier) @_kw
  (arguments . (string (quoted_content) @name))
  (do_block)
  (#eq? @_kw "describe")) @definition.suite
"#;

/// Dafny's highlights, for tree-sitter-dafny, whose crate keeps its query
/// out of its library: keywords (a specification's too: `requires`,
/// `ensures`, `decreases`), built-in types, declarations, calls, members,
/// attributes and literals. Later patterns win (see
/// [`Lang::highlight_parts`]).
///
/// The grammar reads an expression as a chain of ten nodes, one for each
/// level of precedence, whatever the expression is; a call's callee is at
/// the chain's end. And it reads a call after an operator as the whole
/// expression's (`a + F(x)` as `(a + F)(x)`): the callee is the last
/// operand at every level, which each pattern's `.` asks for. Its `<`, `&&`, `||`, `|` and the angle brackets of a
/// type's arguments are tokens of its scanner that leave no node:
/// [`dafny_mended`] draws them.
const DAFNY_HIGHLIGHTS: &str = concat!(
    r#"
(identifier) @variable

[
  "abstract" "as" "assert" "assume" "break" "by" "calc" "case" "class"
  "codatatype" "colemma" "const" "constructor" "continue" "copredicate"
  "datatype" "decreases" "downto" "else" "ensures" "exists" "expect" "export"
  "extends" "for" "forall" "fresh" "function" "ghost" "greatest" "hide" "if"
  "import" "in" "!in" "include" "inductive" "invariant" "is" "iterator" "label"
  "least" "lemma" "match" "method" "modifies" "modify" "module" "nameonly"
  "new" "newtype" "old" "older" "opaque" "opened" "predicate" "print"
  "provides" "reads" "refines" "replaceable" "replaces" "requires" "return"
  "returns" "reveal" "reveals" "static" "then" "to" "trait" "twostate" "type"
  "unchanged" "var" "while" "witness" "yield" "yields"
] @keyword

(rel_op) @operator
(calc_op) @operator
[
  ":=" ":|" ":-" "+" "-" "*" "**" "/" "%" "!" "~" "=" "==" "!=" "!!" ".." "::"
  "=>" "==>" "->" "~>" "-->" ">" ">=" ">>"
] @operator
(rel_op ["in" "!in"] @keyword)

["(" ")" "[" "]" "{" "}"] @punctuation.bracket
["," ";" ":" "."] @punctuation.delimiter

[
  (int_type) (nat_type) (real_type) (bool_type) (char_type) (string_type)
  (object_type) (bitvector_type) (float_type) (ordinal_type) (array_type)
] @type.builtin
["set" "iset" "multiset" "seq" "map" "imap" "nat" "ORDINAL"] @type.builtin

(named_type (qualified_name (identifier) @type))
(type_parameter (identifier) @type)
(class_decl name: (identifier) @type)
(trait_decl name: (identifier) @type)
(datatype_decl name: (identifier) @type)
(newtype_decl name: (identifier) @type)
(synonym_type_decl name: (identifier) @type)
(datatype_ctor name: (identifier) @constructor)
(constructor_pattern . (identifier) @constructor)

(module_definition name: (qualified_name (identifier) @module))
(module_import name: (identifier) @module)
(module_import (qualified_name (identifier) @module))
(refines_clause (qualified_name (identifier) @module))
(replaces_clause (qualified_name (identifier) @module))

(method_decl name: (identifier) @function.definition)
(function_decl name: (identifier) @function.definition)
(constructor_decl name: (identifier) @function.definition)
(iterator_decl name: (identifier) @function.definition)

(formal name: (identifier) @variable.parameter)
(quantifier_var . (identifier) @variable.parameter)
(datatype_formal name: (identifier) @property)
(field_decl name: (identifier) @property)
(constant_field_decl name: (identifier) @constant)
(this_expression) @variable.builtin

(suffix_expression "." (identifier) @property)
(suffix_expression . "#,
    "(equiv_expression (implies_explies_expression (logical_expression (relational_expression (shift_term (term (factor (bitvector_factor (as_expression (unary_expression (name_segment . (identifier) @function) .) .) .) .) .) .) .) .) .) .)",
    r#" . "(")
(suffix_expression . "#,
    "(equiv_expression (implies_explies_expression (logical_expression (relational_expression (shift_term (term (factor (bitvector_factor (as_expression (unary_expression (suffix_expression \".\" (identifier) @function.method .) .) .) .) .) .) .) .) .) .) .)",
    r#" . "(")
"#,
    "(suffix_expression . (equiv_expression (implies_explies_expression (logical_expression (relational_expression (shift_term (term (factor (bitvector_factor (as_expression (unary_expression (generic_expression . (equiv_expression (implies_explies_expression (logical_expression (relational_expression (shift_term (term (factor (bitvector_factor (as_expression (unary_expression (name_segment . (identifier) @function) .) .) .) .) .) .) .) .) .) .)) .) .) .) .) .) .) .) .) .) .) . \"(\")",
    r#"
(labeled_statement (identifier) @label)
(break_statement (identifier) @label)
(continue_statement (identifier) @label)

(attribute) @attribute
(attribute . (identifier) @attribute)
(attribute "}" @attribute)

[(integer_literal) (real_literal)] @number
[(boolean_literal) (null_literal)] @constant.builtin
[(string_literal) (char_literal)] @string

[(line_comment) (block_comment)] @comment
"#
);

/// The Dafny outline: modules, classes, traits, datatypes and their
/// constructors, newtypes and type synonyms; methods, functions, predicates
/// and lemmas (a class's, a trait's or a datatype's own first, so each is a
/// method or a function, as in [`RUST_TAGS`]), constructors, iterators,
/// fields and constants. A lemma is told from a method by its keyword
/// (`outline::refine_kind`); a constructor without a name is named for its
/// keyword, as `new C(…)` calls it.
const DAFNY_TAGS: &str = r#"
(module_definition name: (qualified_name) @name) @definition.module
(class_decl name: (identifier) @name) @definition.class
(trait_decl name: (identifier) @name) @definition.trait
(datatype_decl name: (identifier) @name) @definition.enum
(datatype_ctor name: (identifier) @name) @definition.variant
(newtype_decl name: (identifier) @name) @definition.type
(synonym_type_decl name: (identifier) @name) @definition.type
(class_member (method_decl name: (identifier) @name) @definition.method)
(class_member (function_decl name: (identifier) @name) @definition.method)
(constructor_decl name: (identifier) @name) @definition.method
(constructor_decl . "constructor" @name) @definition.method
(method_decl name: (identifier) @name) @definition.function
(function_decl name: (identifier) @name) @definition.function
(iterator_decl name: (identifier) @name) @definition.function
(field_decl name: (identifier) @name) @definition.field
(constant_field_decl name: (identifier) @name) @definition.constant
"#;

/// Swift's highlights, for tree-sitter-swift, whose own query is written in
/// Neovim's capture names (`@keyword.function`, `@variable.member`,
/// `@function.call`, `@spell`), most of which no style of Clew's matches:
/// keywords and modifiers, declarations, calls, members, types, attributes
/// and macros, `#if` lines, literals and string interpolation. Later
/// patterns win (see [`Lang::highlight_parts`]).
const SWIFT_HIGHLIGHTS: &str = r#"
(simple_identifier) @variable

[
  "actor" "any" "as" "as?" "as!" "associatedtype" "async" "await" "borrowing"
  "break" "case" "class" "consume" "consuming" "continue" "convenience" "copy"
  "deinit" "didSet" "discard" "distributed" "do" "dynamic" "each" "enum"
  "extension" "fallthrough" "fileprivate" "final" "for" "func" "get" "guard"
  "if" "import" "in" "indirect" "infix" "init" "inout" "internal" "is"
  "isolated" "lazy" "let" "macro" "mutating" "nonisolated" "nonmutating"
  "open" "operator" "optional" "override" "package" "postfix"
  "precedencegroup" "prefix" "private" "protocol" "public" "repeat" "required"
  "return" "sending" "set" "some" "static" "struct" "subscript" "switch" "try"
  "typealias" "unowned" "unowned(safe)" "unowned(unsafe)" "unsafe" "var" "weak"
  "while" "willSet" "yield" "@autoclosure" "@escaping"
] @keyword
[
  (throws) (throw_keyword) (catch_keyword) (else) (default_keyword)
  (where_keyword) (getter_specifier) (setter_specifier) (modify_specifier)
  (try_operator) (visibility_modifier) (member_modifier) (function_modifier)
  (property_modifier) (parameter_modifier) (inheritance_modifier)
  (mutation_modifier) (ownership_modifier) (property_behavior_modifier)
] @keyword
(lambda_literal "in" @keyword)

[
  "!" "!=" "!==" "%" "%=" "&&" "&" "*" "*=" "+" "++" "+=" "-" "--" "-=" "->"
  "..." "..<" "/" "/=" "<<" "<=" "=" "==" "===" ">=" ">>" "??" "^" "|" "||"
  "~" "<" ">" "?" (bang) (custom_operator)
] @operator
(ternary_expression ["?" ":"] @operator)

["(" ")" "[" "]" "{" "}"] @punctuation.bracket
["," "." ";" ":"] @punctuation.delimiter
(type_arguments ["<" ">"] @punctuation.bracket)
(type_parameters ["<" ">"] @punctuation.bracket)

[(self_expression) (super_expression)] @variable.builtin
"self" @variable.builtin

(type_identifier) @type
(import_declaration (identifier (simple_identifier) @module))

(function_declaration name: (simple_identifier) @function.definition)
(protocol_function_declaration name: (simple_identifier) @function.definition)
(macro_declaration (simple_identifier) @function.definition)
(parameter external_name: (simple_identifier) @variable.parameter)
(parameter name: (simple_identifier) @variable.parameter)
(lambda_parameter (simple_identifier) @variable.parameter)
(value_argument name: (value_argument_label (simple_identifier) @variable.parameter))

(class_body (property_declaration name: (pattern (simple_identifier) @property)))
(enum_class_body (property_declaration name: (pattern (simple_identifier) @property)))
(protocol_property_declaration name: (pattern (simple_identifier) @property))
(navigation_suffix suffix: (simple_identifier) @property)
(enum_entry name: (simple_identifier) @constant)
(prefix_expression operation: "." target: (simple_identifier) @constant)

(call_expression . (simple_identifier) @function)
(call_expression . (navigation_expression suffix: (navigation_suffix suffix: (simple_identifier) @function.method)))
(call_expression . (prefix_expression operation: "." target: (simple_identifier) @function.method))
((navigation_expression target: (simple_identifier) @type)
  (#match? @type "^[A-Z]"))

(attribute) @attribute
(attribute (user_type (type_identifier) @attribute))
[(macro_invocation) (diagnostic) (availability_condition) (selector_expression)
 (key_path_string_expression) (playground_literal) (external_macro_definition)] @function.macro
(macro_invocation (simple_identifier) @function.macro)
(directive) @keyword
(shebang_line) @comment
(special_literal) @constant.builtin
(statement_label) @label

[(integer_literal) (hex_literal) (oct_literal) (bin_literal) (real_literal)] @number
[(boolean_literal) (nil_literal)] @constant.builtin
[(line_string_literal) (multi_line_string_literal) (raw_string_literal)] @string
[(line_str_text) (multi_line_str_text) (raw_str_part) (raw_str_end_part)] @string
(regex_literal) @string.special
(str_escaped_char) @string.escape
(interpolated_expression) @embedded
(line_string_literal ["\\(" ")"] @punctuation.special)
(multi_line_string_literal ["\\(" ")"] @punctuation.special)
(raw_str_interpolation [(raw_str_interpolation_start) ")"] @punctuation.special)

[(comment) (multiline_comment)] @comment
"#;

/// The Swift outline: classes and actors, structs, enums and their cases,
/// protocols with their requirements (bodyless), extensions (by the type
/// they extend, its members under them), functions and methods (a type's
/// own first, so each is a method, as in [`RUST_TAGS`]), `init`, `deinit`
/// and `subscript` by their keywords, operators by their sign, a type's or
/// a file's properties (not a function's locals: a computed one is a
/// method read as a property, see `outline::refine_kind`), type aliases,
/// associated types and macros.
const SWIFT_TAGS: &str = r#"
(class_declaration declaration_kind: "class" name: (type_identifier) @name) @definition.class
(class_declaration declaration_kind: "actor" name: (type_identifier) @name) @definition.class
(class_declaration declaration_kind: "struct" name: (type_identifier) @name) @definition.struct
(class_declaration declaration_kind: "enum" name: (type_identifier) @name) @definition.enum
(class_declaration declaration_kind: "extension" name: (_) @name) @definition.impl
(protocol_declaration name: (type_identifier) @name) @definition.interface
(enum_entry name: (simple_identifier) @name) @definition.variant
(class_body (function_declaration name: (simple_identifier) @name) @definition.method)
(enum_class_body (function_declaration name: (simple_identifier) @name) @definition.method)
(class_body (function_declaration name: ["+" "-" "*" "/" "%" "==" "!=" "===" "!==" "<" ">" "<=" ">=" "&&" "||" "!" "~" "..." "..<" "??" "+=" "-=" "*=" "/=" "%=" "&" "|" "^" "<<" ">>" (custom_operator)] @name) @definition.method)
(enum_class_body (function_declaration name: ["+" "-" "*" "/" "%" "==" "!=" "===" "!==" "<" ">" "<=" ">=" "&&" "||" "!" "~" "..." "..<" "??" "+=" "-=" "*=" "/=" "%=" "&" "|" "^" "<<" ">>" (custom_operator)] @name) @definition.method)
(protocol_body (protocol_function_declaration name: (simple_identifier) @name) @definition.method)
(protocol_body (protocol_function_declaration name: ["+" "-" "*" "/" "%" "==" "!=" "===" "!==" "<" ">" "<=" ">=" "&&" "||" "!" "~" "..." "..<" "??" "+=" "-=" "*=" "/=" "%=" "&" "|" "^" "<<" ">>" (custom_operator)] @name) @definition.method)
(init_declaration "init" @name) @definition.method
(deinit_declaration "deinit" @name) @definition.method
(subscript_declaration "subscript" @name) @definition.method
(function_declaration name: (simple_identifier) @name) @definition.function
(function_declaration name: ["+" "-" "*" "/" "%" "==" "!=" "===" "!==" "<" ">" "<=" ">=" "&&" "||" "!" "~" "..." "..<" "??" "+=" "-=" "*=" "/=" "%=" "&" "|" "^" "<<" ">>" (custom_operator)] @name) @definition.function
(class_body (property_declaration name: (pattern bound_identifier: (simple_identifier) @name)) @definition.property)
(enum_class_body (property_declaration name: (pattern bound_identifier: (simple_identifier) @name)) @definition.property)
(source_file (property_declaration name: (pattern bound_identifier: (simple_identifier) @name)) @definition.property)
(protocol_body (protocol_property_declaration name: (pattern bound_identifier: (simple_identifier) @name)) @definition.property)
(typealias_declaration name: (type_identifier) @name) @definition.type
(associatedtype_declaration name: (type_identifier) @name) @definition.type
(macro_declaration (simple_identifier) @name) @definition.macro
"#;

/// The capture names of tree-sitter-haskell's highlight query that are not
/// clew's (see [`SQL_CAPTURE_NAMES`]): its `@spell` follows `@comment` on
/// comments, which would leave them unstyled.
const HASKELL_CAPTURE_NAMES: &[(&str, &str)] = &[
    ("boolean", "constant.builtin"),
    ("character", "string"),
    ("spell", ""),
];

/// `query` with each capture renamed as `names` says (`(from, to)`; an empty
/// `to` drops the capture). Only whole capture names are renamed: `@field`
/// is not the start of `@fields`, and an `@` inside a string literal (`"@"`)
/// names no capture.
fn rename_captures(query: &str, names: &[(&str, &str)]) -> String {
    let name_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-');
    let mut out = String::with_capacity(query.len());
    let mut rest = query;
    while let Some(at) = rest.find('@') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let len = after.find(|c| !name_char(c)).unwrap_or(after.len());
        let name = &after[..len];
        match names.iter().find(|(from, _)| *from == name) {
            Some((_, "")) => {}
            Some((_, to)) => {
                out.push('@');
                out.push_str(to);
            }
            None => {
                out.push('@');
                out.push_str(name);
            }
        }
        rest = &after[len..];
    }
    out.push_str(rest);
    out
}

/// The SQL outline: tables and their columns, views, functions, triggers and
/// types. Each `CREATE` names its object right after its keyword (or after
/// `IF NOT EXISTS`); the anchor keeps a trigger's `ON table` and a function's
/// `RETURNS SETOF table` from naming it too.
const SQL_TAGS: &str = r#"
(create_table
  [(keyword_table) (keyword_exists)] .
  (object_reference name: (identifier) @name)) @definition.table
(column_definition name: (identifier) @name) @definition.field
(create_view
  [(keyword_view) (keyword_exists)] .
  (object_reference name: (identifier) @name)) @definition.view
(create_materialized_view
  [(keyword_view) (keyword_exists)] .
  (object_reference name: (identifier) @name)) @definition.view
(create_function
  [(keyword_function) (keyword_exists)] .
  (object_reference name: (identifier) @name)) @definition.function
(create_trigger
  [(keyword_trigger) (keyword_exists)] .
  (object_reference name: (identifier) @name)) @definition.trigger
(create_type
  [(keyword_type) (keyword_exists)] .
  (object_reference name: (identifier) @name)) @definition.type
"#;

/// The Lean outline. A dotted name (`Group.toMonoid`) is several `name`
/// nodes; the outline reads it whole (`outline::located_in`), and the kind of
/// a `definition` — `def`, `theorem`, an `instance` — from its keyword
/// (`outline::refine_kind`).
const LEAN_TAGS: &str = r#"
(definition name: (identifier) @name) @definition.function
(constant name: (identifier) @name) @definition.constant
(opaque name: (identifier) @name) @definition.function
(axiom name: (identifier) @name) @definition.axiom
(structure name: (identifier) @name) @definition.struct
(structure_field name: (identifier) @name) @definition.field
(inductive name: (identifier) @name) @definition.inductive
(class_inductive name: (identifier) @name) @definition.class
(constructor name: (identifier) @name) @definition.constructor
(namespace name: (identifier) @name) @definition.module
"#;

/// The PHP outline. The crate's own query calls a method a function, a trait
/// an interface, and has no enums.
const PHP_TAGS: &str = r#"
(namespace_definition name: (namespace_name) @name) @definition.module
(class_declaration name: (name) @name) @definition.class
(interface_declaration name: (name) @name) @definition.interface
(trait_declaration name: (name) @name) @definition.trait
(enum_declaration name: (name) @name) @definition.enum
(enum_case name: (name) @name) @definition.constant
(method_declaration name: (name) @name) @definition.method
(function_definition name: (name) @name) @definition.function
(property_declaration (property_element name: (variable_name (name) @name))) @definition.field
"#;

/// The C# outline. The crate's own query has classes, interfaces and methods
/// only: no namespaces, structs, enums, records, properties or fields. A
/// destructor is `~` and its class's name, an operator `operator +`, a
/// conversion `operator string` ([`crate::outline`]): the calls in them are
/// theirs.
const CSHARP_TAGS: &str = r#"
(namespace_declaration name: (_) @name) @definition.module
(file_scoped_namespace_declaration name: (_) @name) @definition.module
(class_declaration name: (identifier) @name) @definition.class
(record_declaration name: (identifier) @name) @definition.class
(interface_declaration name: (identifier) @name) @definition.interface
(struct_declaration name: (identifier) @name) @definition.struct
(enum_declaration name: (identifier) @name) @definition.enum
(enum_member_declaration name: (identifier) @name) @definition.constant
(delegate_declaration name: (identifier) @name) @definition.type
(method_declaration name: (identifier) @name) @definition.method
(constructor_declaration name: (identifier) @name) @definition.method
(local_function_statement name: (identifier) @name) @definition.function
(destructor_declaration name: (identifier) @name) @definition.method
(operator_declaration operator: _ @name) @definition.method
(conversion_operator_declaration type: (_) @name) @definition.method
(property_declaration name: (identifier) @name) @definition.property
(field_declaration (variable_declaration (variable_declarator name: (identifier) @name))) @definition.field
"#;

/// The Erlang outline: the module, its functions (one per clause — the
/// outline merges a function's clauses, see `outline::merge_clauses`),
/// records and their fields (a `-record`'s own — never a pattern's or an
/// update's, `State#state{in_state=PS}`, which name no field anew), types
/// and macros.
const ERLANG_TAGS: &str = r#"
(module_attribute name: (atom) @name) @definition.module
(fun_decl clause: (function_clause name: (atom) @name)) @definition.function
(record_decl name: (atom) @name) @definition.struct
(record_decl fields: (record_field name: (atom) @name) @definition.field)
(type_alias name: (type_name name: (atom) @name)) @definition.type
(opaque name: (type_name name: (atom) @name)) @definition.type
(pp_define lhs: (macro_lhs name: (_) @name)) @definition.macro
"#;

/// The Haskell outline: functions and bindings (one per equation — merged,
/// see `outline::merge_clauses`), data types and their constructors and
/// fields, newtypes, type synonyms, classes and their methods; and hspec's
/// and tasty's tests (`it "adds" $ …`, `testCase`) and groups (`describe`,
/// `testGroup`).
const HASKELL_TAGS: &str = r#"
(declarations (function name: (variable) @name) @definition.function)
(declarations (bind name: (variable) @name) @definition.function)
(declarations (function name: (prefix_id (operator) @name)) @definition.function)
(declarations (function (infix operator: (operator) @name)) @definition.function)
(declarations (function (infix operator: (infix_id (variable) @name))) @definition.function)
(data_type name: (name) @name) @definition.type
(newtype name: (name) @name) @definition.type
(type_synonym name: (name) @name) @definition.type
(type_family name: (name) @name) @definition.type
(data_constructor constructor: (record name: (constructor) @name)) @definition.constructor
(data_constructor constructor: (prefix name: (constructor) @name)) @definition.constructor
(field name: (field_name (variable) @name)) @definition.field
(class name: (name) @name) @definition.class
(class_declarations (signature name: (variable) @name) @definition.method)
(class_declarations (signature name: (prefix_id (operator) @name)) @definition.method)
(instance_declarations (function name: (variable) @name) @definition.method)
(instance_declarations (bind name: (variable) @name) @definition.method)
(instance_declarations (function name: (prefix_id (operator) @name)) @definition.method)
(instance_declarations (function (infix operator: (operator) @name)) @definition.method)
(infix
  left_operand: (apply function: (variable) @_fn argument: (literal (string) @name))
  (#any-of? @_fn "it" "specify" "prop" "testCase" "testProperty")) @definition.test
(apply
  function: (apply function: (variable) @_fn argument: (literal (string) @name))
  (#any-of? @_fn "it" "specify" "prop" "testCase" "testProperty")) @definition.test
(infix
  left_operand: (apply function: (variable) @_fn argument: (literal (string) @name))
  (#any-of? @_fn "describe" "context" "testGroup")) @definition.suite
(apply
  function: (apply function: (variable) @_fn argument: (literal (string) @name))
  (#any-of? @_fn "describe" "context" "testGroup")) @definition.suite
"#;

/// The shell outline: a script's functions, in either spelling (`total_of()
/// { … }`, `function total_of { … }`).
const BASH_TAGS: &str = r#"
(function_definition name: (word) @name) @definition.function
"#;

/// The Zig outline: containers bound to a name (structs, enums, unions,
/// opaques), their fields and the functions in them (methods), free
/// functions, and tests. Methods come first, so a function is one or the
/// other (as in [`RUST_TAGS`]).
const ZIG_TAGS: &str = r#"
(variable_declaration (identifier) @name (struct_declaration)) @definition.struct
(variable_declaration (identifier) @name (enum_declaration)) @definition.enum
(variable_declaration (identifier) @name (union_declaration)) @definition.union
(variable_declaration (identifier) @name (opaque_declaration)) @definition.type
(container_field name: (identifier) @name) @definition.field
(struct_declaration (function_declaration name: (identifier) @name) @definition.method)
(enum_declaration (function_declaration name: (identifier) @name) @definition.method)
(union_declaration (function_declaration name: (identifier) @name) @definition.method)
(function_declaration name: (identifier) @name) @definition.function
(test_declaration (string (string_content) @name)) @definition.test
(test_declaration (identifier) @name) @definition.test
"#;

/// Source-oriented tags query for TypeScript/TSX — captures the symbols in real
/// `.ts` source (classes, functions, methods, type aliases, enums, interfaces,
/// arrow-function consts), which the crate's declaration-focused query misses.
const TS_TAGS: &str = r#"
(class_declaration name: (type_identifier) @name) @definition.class
(abstract_class_declaration name: (type_identifier) @name) @definition.class
(function_declaration name: (identifier) @name) @definition.function
(generator_function_declaration name: (identifier) @name) @definition.function
(function_signature name: (identifier) @name) @definition.function
(method_definition name: (property_identifier) @name) @definition.method
(method_signature name: (property_identifier) @name) @definition.method
(abstract_method_signature name: (property_identifier) @name) @definition.method
(interface_declaration name: (type_identifier) @name) @definition.interface
(type_alias_declaration name: (type_identifier) @name) @definition.type
(enum_declaration name: (identifier) @name) @definition.enum
(lexical_declaration
  (variable_declarator
    name: (identifier) @name
    value: [(arrow_function) (function_expression)])) @definition.function
(variable_declaration
  (variable_declarator
    name: (identifier) @name
    value: [(arrow_function) (function_expression)])) @definition.function
;; The same function-valued bindings the JavaScript tags query names: an
;; assignment (`a.b = function () {}`, `Foo.prototype.bar = () => {}`) and an
;; object-literal entry (`{ onClick: () => {} }`). Without them the call graph
;; had no node to attribute the calls in those bodies to, and dropped them.
(assignment_expression
  left: [
    (identifier) @name
    (member_expression property: (property_identifier) @name)
  ]
  right: [(arrow_function) (function_expression)]) @definition.function
(pair
  key: (property_identifier) @name
  value: [(arrow_function) (function_expression)]) @definition.function
;; Interface members and class fields, scoped to the interface/class body so
;; inline object-type properties (e.g. a `{a: number}` parameter annotation)
;; are not swept in. This matches the VS Code / Zed outline, and surfaces the
;; JSDoc that libraries put on function-typed members (chalk's `rgb`, `hex`…).
;; A field whose value is a function is reported as a method by the outline
;; (`outline::located_in`), which is what it is in all but syntax.
(interface_body
  (property_signature name: (property_identifier) @name) @definition.property)
(class_body
  (public_field_definition name: [(property_identifier) (private_property_identifier)] @name) @definition.field)
;; A type alias's object type, which declares its members as an interface
;; does (`type Props = { title: string }`).
(type_alias_declaration
  value: (object_type
    (property_signature name: (property_identifier) @name) @definition.property))
;; A namespace (`namespace Api {}`, `module Api {}`) and an ambient module
;; (`declare module "vue" {}`), with what each declares inside.
(internal_module name: [(identifier) (nested_identifier)] @name) @definition.module
(module name: [(identifier) (nested_identifier)] @name) @definition.module
(module name: (string (string_fragment) @name)) @definition.module
;; An enum's members.
(enum_body (property_identifier) @name @definition.variant)
(enum_body (enum_assignment name: (property_identifier) @name) @definition.variant)
"#;

/// Added to tree-sitter-javascript's own tags query: a class field holding a
/// function (`handler = () => {…}`), which that query leaves out entirely, so
/// the calls in its body had no function to belong to.
/// SCSS over CSS's and its own query: a variable declared (`$gap: 4px`) is
/// a variable, as it is where it is used, and a `//` comment a comment.
const SCSS_REFINEMENTS: &str = r#"
((property_name) @variable (#match? @variable "^\\$"))
(js_comment) @comment
"#;

/// Less over CSS's and its own query: a variable declared (`@gap: 4px`) is
/// a variable, as it is where it is used, and a `//` comment a comment
/// (Less's query also captures it `@spell`, which drew it as text).
const LESS_REFINEMENTS: &str = r#"
((property_name) @variable (#match? @variable "^@"))
(js_comment) @comment
"#;

/// A component file's markup, as HTML's query reads a page's — except that
/// only a plain attribute's value is a string: a directive's (Vue's
/// `@click="save(item)"`) is code, highlighted as the expression it is, and
/// a string over it would be drawn over the expression's first word.
const MARKUP_HIGHLIGHTS: &str = r#"
(tag_name) @tag
(erroneous_end_tag_name) @tag.error
(doctype) @constant
(attribute_name) @attribute
(attribute (attribute_value) @string)
(attribute (quoted_attribute_value) @string)
(comment) @comment
["<" ">" "</" "/>"] @punctuation.bracket
"#;

/// A Vue component's template over HTML's: a directive's name (`v-if`,
/// `v-model`) as a keyword, the attribute or event it binds (`:title`,
/// `@click`) and its modifiers (`.prevent`), and the `{{ }}` around an
/// interpolation. The expressions themselves are TypeScript
/// ([`VUE_INJECTIONS`]).
const VUE_HIGHLIGHTS: &str = r##"
(directive_name) @keyword
(directive_value) @attribute
(dynamic_directive_inner_value) @variable
(directive_modifier) @attribute
["{{" "}}"] @punctuation.special
[":" "@" "#" "."] @punctuation.delimiter
["[" "]"] @punctuation.bracket
"##;

/// A Svelte component's template over HTML's: the words of its blocks and
/// tags (`{#if}`, `{:else}`, `{#each … as …}`, `{@html}`) as keywords, their
/// braces and sigils, and a snippet's name. The expressions are TypeScript
/// ([`SVELTE_INJECTIONS`]).
const SVELTE_HIGHLIGHTS: &str = r##"
["if" "else" "else if" "each" "await" "then" "catch" "as" "key" "html" "snippet" "render" "const" "debug"] @keyword
["{" "}"] @punctuation.special
["#" ":" "/" "@"] @punctuation.delimiter
["(" ")"] @punctuation.bracket
(snippet_name) @function
"##;

/// A page's `<script>` that names no language (no `lang`, no `type`): the
/// JavaScript a browser runs.
const HTML_SCRIPT: &str = r#"
((script_element (start_tag) @_tag (raw_text) @injection.content)
 (#not-match? @_tag "\\s(lang|type)\\s*=")
 (#set! injection.language "javascript"))
"#;

/// An Astro component's `<script>` that names no language: TypeScript,
/// which Astro compiles its scripts as.
const ASTRO_SCRIPT: &str = r#"
((script_element (start_tag) @_tag (raw_text) @injection.content)
 (#not-match? @_tag "\\s(lang|type)\\s*=")
 (#set! injection.language "typescript"))
"#;

/// A page's (and a component file's) other `<script>`s and its `<style>`s:
/// JavaScript for a JavaScript `type`, JSON for a data block
/// (`application/json`, an import map, JSON-LD), and the language a `lang`
/// names (`<script lang="ts">`, `<style lang="scss">`); a `<style>` with no
/// `lang` is CSS. A script of another `type` (a template) is left as text.
const HTML_BLOCKS: &str = r#"
((script_element (start_tag) @_tag (raw_text) @injection.content)
 (#not-match? @_tag "\\slang\\s*=")
 (#match? @_tag "\\stype\\s*=\\s*[\"']?(module|text/javascript|application/javascript|text/ecmascript|application/ecmascript|text/babel|text/jsx)[\"'\\s>]")
 (#set! injection.language "javascript"))
((script_element (start_tag) @_tag (raw_text) @injection.content)
 (#not-match? @_tag "\\slang\\s*=")
 (#match? @_tag "\\stype\\s*=\\s*[\"']?(application/json|importmap|application/ld\\+json|speculationrules)[\"'\\s>]")
 (#set! injection.language "json"))
(script_element
  (start_tag
    (attribute
      (attribute_name) @_attr
      [(attribute_value) @injection.language
       (quoted_attribute_value (attribute_value) @injection.language)]))
  (raw_text) @injection.content
  (#eq? @_attr "lang"))
((style_element (start_tag) @_tag (raw_text) @injection.content)
 (#not-match? @_tag "\\slang\\s*=")
 (#set! injection.language "css"))
(style_element
  (start_tag
    (attribute
      (attribute_name) @_attr
      [(attribute_value) @injection.language
       (quoted_attribute_value (attribute_value) @injection.language)]))
  (raw_text) @injection.content
  (#eq? @_attr "lang"))
"#;

/// A Vue template's expressions — an interpolation's (`{{ user.name }}`)
/// and a directive's value (`v-if="open"`, `:title="t('x')"`,
/// `@click="save"`) — read as the TypeScript they are.
const VUE_INJECTIONS: &str = r#"
((interpolation (raw_text) @injection.content)
 (#set! injection.language "typescript"))
(directive_attribute
  (quoted_attribute_value (attribute_value) @injection.content)
  (#set! injection.language "typescript"))
"#;

/// A Svelte template's expressions — `{count}`, a block's condition, an
/// attribute's `{value}` — read as the TypeScript they are.
const SVELTE_INJECTIONS: &str = r#"
((svelte_raw_text) @injection.content
 (#set! injection.language "typescript"))
"#;

/// CSS, HTML and SQL written in a tagged template: CSS-in-JS (`css`,
/// `keyframes`, `createGlobalStyle`, styled-components' `styled.div`,
/// `styled(Button)` and `.attrs(…)`), lit's `html` and `svg`, and `sql`.
///
/// A file's CSS templates are read together as one stylesheet, so that a
/// declaration a `${…}` splits (`color: ${c};`) still reads as one. That is
/// the only combined pattern: tree-sitter-highlight orders the layers of
/// several combined patterns by pattern rather than by place, and the
/// highlighting of all but one went missing. HTML and SQL are read a piece
/// at a time, between their `${…}`.
const ECMA_INJECTIONS: &str = r#"
(call_expression
  function: [
    (identifier) @_tag
    (member_expression object: (identifier) @_tag)
    (call_expression function: (identifier) @_tag)
    (call_expression function: (member_expression object: (identifier) @_tag))
    (call_expression function: (member_expression object: (member_expression object: (identifier) @_tag)))
    (call_expression function: (member_expression object: (call_expression function: (identifier) @_tag)))
  ]
  arguments: (template_string (string_fragment) @injection.content)
  (#any-of? @_tag "css" "keyframes" "createGlobalStyle" "injectGlobal" "styled")
  (#set! injection.language "css")
  (#set! injection.combined)
  (#set! injection.include-children))
(call_expression
  function: (identifier) @_tag
  arguments: (template_string (string_fragment) @injection.content)
  (#any-of? @_tag "html" "svg")
  (#set! injection.language "html"))
(call_expression
  function: (identifier) @_tag
  arguments: (template_string (string_fragment) @injection.content)
  (#eq? @_tag "sql")
  (#set! injection.language "sql"))
"#;

const JS_EXTRA_TAGS: &str = r#"
(field_definition
  property: (property_identifier) @name
  value: [(arrow_function) (function_expression)]) @definition.method
;; A class's fields, `#private` ones too; one holding a function is a method
;; (`outline::refine_kind`).
(field_definition
  property: [(property_identifier) (private_property_identifier)] @name) @definition.field
"#;

/// JavaScript's and TypeScript's outline, beyond each one's own query.
///
/// - A module's own bindings — `export const routes = [...]`, `const store =
///   defineStore(…)`, a styled component, `let cache = new Map()` — each a
///   constant or a variable, or a function when its value is one: a
///   component made by `memo(…)` or `forwardRef(…)` too
///   (`outline::refine_kind`). A function's locals are not listed.
/// - `export default function () {}` and `export default () => …`, which
///   have no name of their own: the module's `default`.
/// - A class's `#private` methods.
/// - A test file's suites and tests as Jest, Vitest, Mocha, node:test, Bun,
///   Playwright and Deno write them: `describe('cart', …)`, `it.only('adds',
///   …)`, `test.each(rows)('adds %i', …)`, `test.describe('login', …)`,
///   `Deno.test('parses', …)` — each named by its title, a test in the
///   suite that holds it.
const ECMA_TAGS: &str = r#"
(program
  (lexical_declaration
    (variable_declarator name: (identifier) @name)) @definition.constant)
(program
  (variable_declaration
    (variable_declarator name: (identifier) @name)) @definition.constant)
(program
  (export_statement
    declaration: (lexical_declaration
      (variable_declarator name: (identifier) @name)) @definition.constant))
(program
  (export_statement
    declaration: (variable_declaration
      (variable_declarator name: (identifier) @name)) @definition.constant))
(export_statement
  "default" @name
  value: [(function_expression) (arrow_function)]) @definition.function
(export_statement
  "default" @name
  value: (class)) @definition.class
(method_definition name: (private_property_identifier) @name) @definition.method
(call_expression
  function: [
    (identifier) @_fn
    (member_expression object: (identifier) @_fn)
    (member_expression object: (member_expression object: (identifier) @_fn))
    (call_expression function: (member_expression object: (identifier) @_fn))
  ]
  arguments: (arguments . [(string (string_fragment) @name) (template_string) @name])
  (#any-of? @_fn "describe" "suite" "context")) @definition.suite
(call_expression
  function: [
    (member_expression object: (identifier) @_obj property: (property_identifier) @_fn)
    (member_expression object: (member_expression object: (identifier) @_obj property: (property_identifier) @_fn))
  ]
  arguments: (arguments . [(string (string_fragment) @name) (template_string) @name])
  (#eq? @_obj "test")
  (#eq? @_fn "describe")) @definition.suite
(call_expression
  function: [
    (identifier) @_fn
    (member_expression object: (identifier) @_fn property: (property_identifier) @_how)
    (member_expression object: (member_expression object: (identifier) @_fn property: (property_identifier) @_how))
    (call_expression function: (member_expression object: (identifier) @_fn))
  ]
  arguments: (arguments . [(string (string_fragment) @name) (template_string) @name])
  (#any-of? @_fn "it" "test" "specify" "bench")
  (#not-any-of? @_how "describe" "beforeEach" "afterEach" "beforeAll" "afterAll" "use" "extend" "step" "fixme")) @definition.test
(call_expression
  function: (member_expression object: (identifier) @_obj property: (property_identifier) @_fn)
  arguments: (arguments . [(string (string_fragment) @name) (template_string) @name])
  (#eq? @_obj "Deno")
  (#eq? @_fn "test")) @definition.test
"#;

/// A stylesheet's outline (CSS's, and the base of SCSS's and Less's): each
/// rule by its selectors, each `@media`, `@supports`, `@container`,
/// `@layer` or other block at-rule holding the rules inside it (its name
/// the at-rule's head, `outline::stylesheet_name`), each `@keyframes`, and
/// each custom property (`--brand: #333`).
const CSS_TAGS: &str = r#"
(rule_set (selectors) @name) @definition.rule
(media_statement) @name @definition.module
(supports_statement) @name @definition.module
(at_rule (block)) @name @definition.module
(keyframes_statement) @name @definition.module
(declaration (property_name) @name (#match? @name "^--")) @definition.variable
"#;

/// SCSS's own declarations over CSS's outline: a mixin, a function, and a
/// variable the stylesheet declares at its top (`$gap: 4px`).
const SCSS_TAGS: &str = r#"
(mixin_statement name: (identifier) @name) @definition.macro
(function_statement name: (identifier) @name) @definition.function
(stylesheet (declaration (property_name) @name (#match? @name "^\\$")) @definition.variable)
"#;

/// Less's own declarations over CSS's outline: a mixin (`.bordered() {}`)
/// and a variable declared at the top (`@gap: 4px`).
const LESS_TAGS: &str = r#"
(mixin_definition [(class_name) (id_name)] @name) @definition.macro
(stylesheet (declaration (property_name) @name (#match? @name "^@")) @definition.variable)
"#;

/// A page's outline: its headings (`<h2>Pricing</h2>`, by their text), and
/// each element with an `id` — what a link or a script names it by — as
/// `#id` (`outline::markup_name`).
const HTML_TAGS: &str = r#"
(element
  (start_tag (tag_name) @name)
  (#match? @name "^[hH][1-6]$")) @definition.section
(element
  (start_tag
    (attribute
      (attribute_name) @_attr
      [(attribute_value) @name (quoted_attribute_value (attribute_value) @name)]))
  (#eq? @_attr "id")) @definition.field
"#;

/// A JSON file's outline: its top-level keys and the keys of each of their
/// objects — a `package.json`'s `scripts` and each script, a `tsconfig`'s
/// `compilerOptions` and each option — two levels, however deep the file
/// goes.
const JSON_TAGS: &str = r#"
(document
  (object
    (pair key: (string (string_content) @name)) @definition.field))
(document
  (object
    (pair
      value: (object
        (pair key: (string (string_content) @name)) @definition.field))))
"#;

/// A YAML file's outline: two levels of its keys, as a JSON file's — a
/// workflow's `jobs` and each job, a chart's `spec` and each part of it —
/// in each of its documents, one written as JSON too. Of a file that is a
/// list, its items by the `name` each gives (a playbook's plays and tasks).
/// (`<<`, which takes in another's keys, is none:
/// `outline::located_in_tree`.)
const YAML_TAGS: &str = r#"
(document
  (block_node
    (block_mapping
      (block_mapping_pair key: (_) @name) @definition.field)))
(document
  (block_node
    (block_mapping
      (block_mapping_pair
        value: (block_node
          (block_mapping
            (block_mapping_pair key: (_) @name) @definition.field))))))
(document
  (block_node
    (block_sequence
      (block_sequence_item
        (block_node
          (block_mapping
            (block_mapping_pair key: (_) @_key value: (flow_node) @name)))) @definition.field))
  (#eq? @_key "name"))
(document
  (flow_node
    (flow_mapping
      (flow_pair key: (_) @name) @definition.field)))
(document
  (flow_node
    (flow_mapping
      (flow_pair
        value: (flow_node
          (flow_mapping
            (flow_pair key: (_) @name) @definition.field))))))
"#;

/// A TOML file's outline: its tables by the names in their heads
/// (`[package]`, `[tool.ruff.lint]`), each with its keys, the keys over the
/// first of them, and a list's items (`[[bin]]`), each without: a lock file
/// has the same four in every one (`outline::list_item_name`).
const TOML_TAGS: &str = r#"
(document
  (pair . (_) @name) @definition.field)
(document
  (table . (_) @name) @definition.field)
(document
  (table_array_element . (_) @name) @definition.field)
(document
  (table (pair . (_) @name) @definition.field))
"#;

/// Added to tree-sitter-python's own tags query, which has a module's
/// assignments, its classes and its functions: a class's fields — a
/// dataclass's, a pydantic or Django model's, an enum's members, each an
/// assignment in the class's body. A model read in the outline showed its
/// methods and none of what it holds. And a module's type aliases (PEP
/// 695's `type Vector = list[float]`, generic ones too), which the
/// outline left out.
const PYTHON_EXTRA_TAGS: &str = r#"
(class_definition
  body: (block
    (expression_statement
      (assignment left: (identifier) @name) @definition.field)))
(module
  (type_alias_statement
    left: [
      (type (identifier) @name)
      (type (generic_type (identifier) @name))
    ]) @definition.type)
"#;

/// A function a macro makes, named by its argument — jemalloc's
/// `TEST_BEGIN(test_alloc_max) { … }`, which the grammar reads as a
/// definition of `(test_alloc_max)` of the type `TEST_BEGIN` (the macro
/// after a `TEST_END` reads as the function's name, its argument its one
/// parameter's type: [`crate::outline`] names it by the argument).
const C_MACRO_FUNCTION_TAGS: &str = r#"
(function_definition
  declarator: (parenthesized_declarator (identifier) @name)) @definition.function
"#;

/// Added to the C and C++ grammars' own tags queries, which have a union
/// only where a variable of it is declared (`union Value v;` — no
/// definition, see `outline::names_a_c_type_again`) and no typedef of a
/// function pointer, the type a callback is declared with (`typedef int
/// (*order_cb)(const Order *order);`): a union with a body is a type as a
/// struct with one is, and the callback's typedef one as any typedef.
const C_TYPE_TAGS: &str = r#"
(union_specifier name: (type_identifier) @name body: (_)) @definition.class
(type_definition
  declarator: (function_declarator
    declarator: (parenthesized_declarator
      (pointer_declarator declarator: (type_identifier) @name)))) @definition.type
"#;

/// Added to tree-sitter-cpp's own tags query, whose member defined outside
/// its class is only `Class::name` with a plain class name: a class
/// template's (`template <typename T> int Box<T>::size() const`) and one
/// named through a namespace too (`detail::Box<T>::size`, `ns::Cls::f`) were
/// no definitions, and the calls in their bodies had no function to belong
/// to. So were a destructor's (`~FunctionMocker() override { … }`, `Foo::
/// ~Foo()`), named `~` and its class's name ([`crate::outline`]), and an
/// operator's (`bool Foo::operator==(…)`, `void operator delete(…)`), by
/// its `operator` name.
const CPP_EXTRA_TAGS: &str = r#"
(function_declarator
  declarator: (qualified_identifier
    scope: (template_type)
    name: (identifier) @name)) @definition.method
(function_declarator
  declarator: (qualified_identifier
    name: (qualified_identifier
      name: (identifier) @name))) @definition.method
(function_declarator
  declarator: (qualified_identifier
    name: (qualified_identifier
      name: (qualified_identifier
        name: (identifier) @name)))) @definition.method
(function_declarator
  declarator: (destructor_name (identifier) @name)) @definition.method
(function_declarator
  declarator: (operator_name) @name) @definition.function
(function_declarator
  declarator: (qualified_identifier
    name: (operator_name) @name)) @definition.method
(function_declarator
  declarator: (qualified_identifier
    name: (destructor_name (identifier) @name))) @definition.method
"#;

/// Added to tree-sitter-java's own tags query, which has no constructors: the
/// calls a constructor makes had no function to belong to, and `new Foo()` had
/// nothing to resolve to. Nor has it a record, an enum or an annotation
/// type: none was a type of the project — on no map, in no outline — and
/// the methods of one were listed as its file's own.
const JAVA_EXTRA_TAGS: &str = r#"
(constructor_declaration name: (identifier) @name) @definition.method
(compact_constructor_declaration name: (identifier) @name) @definition.method
(record_declaration name: (identifier) @name) @definition.class
(enum_declaration name: (identifier) @name) @definition.enum
(enum_constant name: (identifier) @name) @definition.constant
(annotation_type_declaration name: (identifier) @name) @definition.interface
"#;

/// Source-oriented tags query for Rust. The crate's bundled query lumps every
/// ADT — struct, enum, union, and type alias — under `@definition.class`, so the
/// outline mislabels a Rust `enum` as "class". This mirrors the bundled query
/// (same patterns / order, so method-vs-function dedup is unchanged) but tags
/// each ADT and traits with their real kind. A function is a method in an
/// `impl` or a trait only: any `declaration_list` — an inline `mod`'s body,
/// an `extern` block's — made the functions of a module methods. A trait's
/// required methods (`fn area(&self) -> f64;`) are its items too, declared
/// without a body as an interface's are: a trait's outline listed only the
/// methods it provides. Its associated types (`type Item;`) are its items as
/// well; and an `extern` block's functions (`fn abs(x: i32) -> i32;`) are the
/// module's, foreign, without a body.
const RUST_TAGS: &str = r#"
(struct_item name: (type_identifier) @name) @definition.struct
(enum_item name: (type_identifier) @name) @definition.enum
(union_item name: (type_identifier) @name) @definition.union
(type_item name: (type_identifier) @name) @definition.type
(trait_item body: (declaration_list
    (associated_type name: (type_identifier) @name) @definition.type))
(foreign_mod_item body: (declaration_list
    (function_signature_item name: (identifier) @name) @definition.function))
(impl_item body: (declaration_list
    (function_item name: (identifier) @name) @definition.method))
(trait_item body: (declaration_list
    (function_item name: (identifier) @name) @definition.method))
(trait_item body: (declaration_list
    (function_signature_item name: (identifier) @name) @definition.method))
(function_item name: (identifier) @name) @definition.function
(trait_item name: (type_identifier) @name) @definition.trait
(mod_item name: (identifier) @name) @definition.module
(macro_definition name: (identifier) @name) @definition.macro
(const_item name: (identifier) @name) @definition.constant
(static_item name: (identifier) @name) @definition.static
(field_declaration_list
    (field_declaration name: (field_identifier) @name) @definition.field)
(enum_variant_list (enum_variant name: (identifier) @name) @definition.variant)
"#;

/// Whether C-family `source` uses syntax that only C++ has.
///
/// The markers are shapes C cannot write: a namespace opener (`namespace` —
/// or `using namespace` — followed by a NAME or `{`), a `template <` clause, a
/// `class Name {`/`:`/`;` head, an access label (`public:`…) INSIDE a
/// struct/union/class body, a `::` outside a C23 `[[attribute]]`, and an
/// extension-less standard header (`<vector>`) or a C++ header include. The
/// keywords alone are not markers: C code may use `namespace`, `template` or
/// `class` as ordinary identifiers (`template = load();`, `namespace = ns;`),
/// and `public:` as a `goto` label in a function body. Only contrived C still
/// trips a marker — one of those words declared a typedef name and used as a
/// type (`class x;`), or a discarded comparison opening a line
/// (`template < n;`). `extern "C"` is NOT a marker — C headers carry it inside
/// `#ifdef __cplusplus` for C++ callers. Only the first 256 KiB are read, so a
/// huge generated header costs O(1).
/// Whether a source named as JSON is YAML: its first line that holds
/// anything (a `#` comment aside) is a mapping's `key: value`, a list's
/// `- item`, or the `---` that opens a document — which JSON (a `{`, `[`,
/// `"`, number, `true`/`false`/`null`, or JSONC's `//` comment) never is.
fn looks_like_yaml(source: &str) -> bool {
    let Some(first) = source
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
    else {
        return false;
    };
    if first == "---" || first.starts_with("- ") {
        return true;
    }
    let key: String = first
        .chars()
        .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '@'))
        .collect();
    !key.is_empty()
        && !matches!(key.as_str(), "true" | "false" | "null")
        && !key.starts_with(|c: char| c.is_ascii_digit() || c == '-')
        && first[key.len()..].trim_start().starts_with(':')
}

fn looks_like_cpp(source: &str) -> bool {
    const SCAN: usize = 256 * 1024;
    let mut end = source.len().min(SCAN);
    while !source.is_char_boundary(end) {
        end -= 1;
    }
    let mut in_block_comment = false;
    // Per open `{`, whether it opened a struct/union/class body: the one place
    // an access label is C++ rather than a C `goto` label.
    let mut records: Vec<bool> = Vec::new();
    // The last non-empty code line, whose text heads a `{` that sits alone on
    // the next line (`struct S` / `{`).
    let mut prev = String::new();
    for raw in source[..end].lines() {
        let mut line = raw.trim();
        if in_block_comment {
            match line.find("*/") {
                Some(close) => {
                    in_block_comment = false;
                    line = line[close + 2..].trim();
                }
                None => continue,
            }
        }
        if let Some(open) = line.find("/*") {
            in_block_comment = !line[open..].contains("*/");
            line = line[..open].trim();
        }
        if let Some(open) = line.find("//") {
            line = line[..open].trim();
        }
        if line.is_empty() {
            continue;
        }
        // Read before the literals go: a quoted include's header name IS a
        // string literal, and `#include "x.hpp"` is C++ by that name alone.
        if includes_cpp_header(line) {
            return true;
        }
        let code = without_string_literals(line, &['"', '\'']);
        if is_cpp_line(&code) || access_label_in_record(&code, &prev, &mut records) {
            return true;
        }
        prev = code;
    }
    false
}

/// Keep `records` (see [`looks_like_cpp`]) current across `line`'s braces,
/// and say whether one of its statements starts with an access label while
/// the innermost open brace is a struct/union/class body. `prev` is the code
/// line before, which heads a `{` that opens this line.
fn access_label_in_record(line: &str, prev: &str, records: &mut Vec<bool>) -> bool {
    let mut rest = line;
    let mut first = true;
    loop {
        let cut = rest.find(['{', '}', ';']);
        let statement = rest[..cut.unwrap_or(rest.len())].trim();
        if records.last() == Some(&true) && starts_with_access_label(statement) {
            return true;
        }
        let Some(at) = cut else {
            return false;
        };
        match rest.as_bytes()[at] {
            b'{' => {
                let head = if statement.is_empty() && first {
                    prev
                } else {
                    statement
                };
                records.push(is_record_head(head));
            }
            b'}' => {
                records.pop();
            }
            _ => {}
        }
        rest = &rest[at + 1..];
        first = false;
    }
}

/// `public:`, `private:` or `protected:` (a space before the colon allowed),
/// but not a `public::` scope.
fn starts_with_access_label(statement: &str) -> bool {
    ["public", "private", "protected"].iter().any(|label| {
        statement.strip_prefix(label).is_some_and(|rest| {
            let rest = rest.trim_start();
            rest.starts_with(':') && !rest.starts_with("::")
        })
    })
}

/// Whether the text before a `{` opens a struct/union/class body — not a
/// function returning one (`struct s *make(void) {`) or an initializer
/// (`struct s v = {`).
fn is_record_head(head: &str) -> bool {
    let h = head.trim();
    let h = h
        .strip_prefix("typedef")
        .filter(|r| r.starts_with(char::is_whitespace))
        .map_or(h, str::trim_start);
    let keyword = h
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .next()
        .unwrap_or("");
    matches!(keyword, "struct" | "union" | "class") && !h.contains(['(', '='])
}

/// One comment-free, string-free line of [`looks_like_cpp`].
fn is_cpp_line(line: &str) -> bool {
    if opens_namespace(line) || opens_template(line) {
        return true;
    }
    if let Some(rest) = line.strip_prefix("class ") {
        let rest = rest.trim_start();
        let name_len = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        let after = rest[name_len..].trim_start();
        if name_len > 0
            && (after.is_empty()
                || after.starts_with(['{', ':', ';'])
                || after.starts_with("final"))
        {
            return true;
        }
    }
    if let Some(at) = line.find("::")
        && !line[..at].contains("[[")
    {
        return true;
    }
    false
}

/// Whether a comment-free line (string literals KEPT: a quoted header name
/// is one) includes a C++ header: one with a C++ extension, in either form
/// (`#include "x.hpp"`, `#include <x.hh>`), or an extension-less standard
/// header (`<vector>`). The directive may be spaced (`#  include`).
fn includes_cpp_header(line: &str) -> bool {
    let Some(header) = line
        .strip_prefix('#')
        .and_then(|directive| directive.trim_start().strip_prefix("include"))
    else {
        return false;
    };
    let header = header.trim();
    if !header.starts_with(['<', '"']) {
        return false; // `#include_next`, `#includes`, a macro-named header
    }
    let name = header.trim_matches(|c| matches!(c, '<' | '>' | '"'));
    let cpp_ext = [".hpp", ".hh", ".hxx", ".ipp", ".h++"]
        .iter()
        .any(|e| name.ends_with(e));
    cpp_ext || (header.starts_with('<') && !name.contains('.'))
}

/// `line` without a leading `word` that is followed by whitespace.
fn after_word<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    line.strip_prefix(word)
        .filter(|rest| rest.starts_with(char::is_whitespace))
        .map(str::trim_start)
}

/// A namespace opener, alias or using-directive: `namespace` followed by a
/// NAME (`namespace util {`, `namespace a::b {`, `namespace fs = …;`) or by
/// `{` (an anonymous namespace), optionally after `inline` or `using`. C can
/// use the word as an identifier (`namespace = ns;`, `namespace(x)`), which
/// never puts a name or a `{` right after it.
fn opens_namespace(line: &str) -> bool {
    let line = after_word(line, "inline")
        .or_else(|| after_word(line, "using"))
        .unwrap_or(line);
    let Some(rest) = line.strip_prefix("namespace") else {
        return false;
    };
    let after = rest.trim_start();
    let named =
        after.len() < rest.len() && after.starts_with(|c: char| c.is_alphabetic() || c == '_');
    named || after.starts_with('{')
}

/// A `template <…>` clause (`template<` too). C can use `template` as an
/// identifier (`template = load();`), which is never followed by a `<` that
/// opens a line.
fn opens_template(line: &str) -> bool {
    line.strip_prefix("template")
        .is_some_and(|rest| rest.trim_start().starts_with('<'))
}

/// `line` with the contents of every literal delimited by one of `quotes`
/// removed (the delimiters stay, so the literal still separates what is on
/// either side of it), with `\` escaping the next character inside one. For
/// the text scans that must not read inside a literal: a `"a::b"` in a C
/// string is not C++ scope syntax, and a `"test-utils"` feature name in a Rust
/// attribute is not a test marker. An unterminated literal runs to the end.
pub(crate) fn without_string_literals(line: &str, quotes: &[char]) -> String {
    let mut out = String::with_capacity(line.len());
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for c in line.chars() {
        match quote {
            Some(q) => {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                    out.push(c);
                }
            }
            None => {
                if quotes.contains(&c) {
                    quote = Some(c);
                }
                out.push(c);
            }
        }
    }
    out
}

/// Whether a `.cls` file's `source` is a class of a language that is not
/// LaTeX: one with no command of LaTeX's anywhere in it.
fn is_another_class(source: &str) -> bool {
    let command = |(at, _): (usize, &str)| {
        source[at + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '@')
    };
    let class = source.contains("class ") || source.contains("VERSION 1.0 CLASS");
    class && !source.match_indices('\\').any(command)
}

/// Detect the language key from a file path (by extension).
pub fn detect(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?;
    if let Some(lang) = Lang::ALL.iter().find(|l| l.file_names().contains(&name)) {
        return Some(lang.key());
    }
    // A two-part extension (`.app.src`) before the plain one.
    let lower = name.to_ascii_lowercase();
    // AnTT's kernel keeps what it has checked in a format of its own, which
    // the language's grammar does not read.
    if lower.ends_with(".core.antt") {
        return None;
    }
    if let Some(lang) = Lang::ALL.iter().find(|l| {
        l.extensions()
            .iter()
            .any(|e| e.contains('.') && lower.ends_with(&format!(".{e}")))
    }) {
        return Some(lang.key());
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Lang::ALL
        .iter()
        .find(|l| l.extensions().contains(&ext.as_str()))
        .map(|l| l.key())
}

/// Whether the file at `path` is a document's, by its name
/// ([`Lang::is_document`]): as [`detect`] has it, without asking every
/// language — it is asked of every file of a project, and of every node of
/// its graphs.
pub fn is_document(path: &Path) -> bool {
    const DOCUMENTS: [Lang; 3] = [Lang::Latex, Lang::Bibtex, Lang::Typst];
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    DOCUMENTS
        .iter()
        .flat_map(|lang| lang.extensions())
        .any(|known| known.eq_ignore_ascii_case(ext))
}

/// Language key for a markdown fence tag (```rust, ```py, …), accepting the
/// common aliases LLMs emit. `None` for unknown/absent tags → plain rendering.
pub fn lang_for_fence(tag: &str) -> Option<&'static str> {
    let tag = tag.trim().to_ascii_lowercase();
    Lang::ALL
        .iter()
        .find(|l| l.key() == tag || l.fence_aliases().contains(&tag.as_str()))
        .map(|l| l.key())
}

/// The code a component file runs, as the language it is written in: a Vue
/// or Svelte component's `<script>` blocks (`<script setup>` and the
/// module script alike) and an Astro component's frontmatter and scripts,
/// with everything else in the file — the template, the styles — blanked to
/// spaces, so every byte and line is where the file has it. TypeScript
/// where a script says `lang="ts"` (`"tsx"`, TSX) and in Astro, which
/// compiles its scripts as TypeScript; JavaScript otherwise. A script of
/// another `type` (JSON, a template) is not code. `None` for a file of any
/// other language, or a component with no script.
pub fn script_view(source: &str, lang: Lang) -> Option<(Lang, String)> {
    if !matches!(lang, Lang::Vue | Lang::Svelte | Lang::Astro) {
        return None;
    }
    let tree = parse(source, lang)?;
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    let mut script = match lang {
        Lang::Astro => Lang::TypeScript,
        _ => Lang::JavaScript,
    };
    if lang == Lang::Astro
        && let Some((inner, close, _)) = astro_frontmatter(source)
    {
        ranges.push(inner..close);
    }
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if node.kind() != "script_element" {
            let mut cursor = node.walk();
            stack.extend(node.named_children(&mut cursor));
            continue;
        }
        let mut cursor = node.walk();
        let children: Vec<_> = node.named_children(&mut cursor).collect();
        let tag = children
            .iter()
            .find(|c| c.kind() == "start_tag")
            .and_then(|t| source.get(t.byte_range()))
            .unwrap_or("")
            .to_ascii_lowercase();
        let attr = |name: &str| -> Option<String> {
            let at = tag.find(&format!(" {name}="))? + name.len() + 2;
            let value = tag[at..].trim_start_matches(['"', '\'']);
            Some(
                value
                    .split(['"', '\'', ' ', '>'])
                    .next()
                    .unwrap_or("")
                    .to_string(),
            )
        };
        let code = match attr("type").as_deref() {
            None
            | Some("module" | "text/javascript" | "application/javascript" | "text/typescript") => {
                true
            }
            Some(_) => false,
        };
        if !code {
            continue;
        }
        match attr("lang").as_deref() {
            Some("ts" | "typescript") if script == Lang::JavaScript => script = Lang::TypeScript,
            Some("tsx") => script = Lang::Tsx,
            _ => {}
        }
        if let Some(raw) = children.iter().find(|c| c.kind() == "raw_text") {
            ranges.push(raw.byte_range());
        }
    }
    if ranges.is_empty() {
        return None;
    }
    let mut view: Vec<u8> = source
        .bytes()
        .map(|b| if matches!(b, b'\n' | b'\r') { b } else { b' ' })
        .collect();
    for range in ranges {
        view[range.clone()].copy_from_slice(&source.as_bytes()[range]);
    }
    Some((script, String::from_utf8(view).ok()?))
}

/// The language to read `source` as for what is IN its code — its
/// outline, imports, calls, docs and weak spots — and the text to read:
/// [`Lang::for_source`]'s, with a component file's script read as the
/// code it is ([`script_view`]).
///
/// And Rust's with a spaced `macro_rules ! name` closed up
/// ([`rust_macro_rules_view`]).
pub fn read_as<'a>(key: &str, source: &'a str) -> Option<(Lang, std::borrow::Cow<'a, str>)> {
    let lang = Lang::for_source(key, source)?;
    Some(match script_view(source, lang) {
        Some((script, view)) => (script, std::borrow::Cow::Owned(view)),
        None => match lang
            .is_rust_like()
            .then(|| rust_macro_rules_view(source))
            .flatten()
        {
            Some(view) => (lang, std::borrow::Cow::Owned(view)),
            None => (lang, std::borrow::Cow::Borrowed(source)),
        },
    })
}

/// Rust `source` with the `!` of each `macro_rules ! name { … }` moved
/// against its `macro_rules` — a definition as a token stream prints it, in
/// code a tool wrote out (prisma-client-rust's `db.rs`) — or `None` where
/// it has none. The compiler reads the spaced one; the grammar reads a
/// definition only at `macro_rules!`, so the outline listed no such macro,
/// and a `pub use _select_user as select;` under it named a library the
/// project does not have.
///
/// The same bytes long, a space and the `!` changing places: every position
/// in it is the source's. Only where an item can begin — at the start, or
/// after a `;`, a brace or an attribute — so a comment's or a doc's words
/// are left as they are.
fn rust_macro_rules_view(source: &str) -> Option<String> {
    const WORD: &str = "macro_rules";
    let bytes = source.as_bytes();
    let mut view: Option<Vec<u8>> = None;
    let mut from = 0;
    while let Some(found) = source[from..].find(WORD) {
        let at = from + found;
        let after = at + WORD.len();
        from = after;
        let before = source[..at].trim_end();
        if !(before.is_empty() || before.ends_with([';', '{', '}', ']'])) {
            continue;
        }
        let gap = bytes[after..]
            .iter()
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .count();
        if gap == 0 || bytes.get(after + gap) != Some(&b'!') {
            continue;
        }
        let name = source[after + gap + 1..].trim_start_matches([' ', '\t']);
        if !name.starts_with(|c: char| c.is_alphabetic() || c == '_') {
            continue;
        }
        let view = view.get_or_insert_with(|| bytes.to_vec());
        view[after] = b'!';
        view[after + gap] = b' ';
    }
    String::from_utf8(view?).ok()
}

/// Resolve a runtime language string (e.g. notebook kernel metadata) to the
/// `'static` key `highlight_lines` accepts, when it names a supported language.
pub fn static_key(name: &str) -> Option<&'static str> {
    Lang::from_key(name).map(Lang::key)
}

/// Human-readable language name for a key.
pub fn lang_name(key: &str) -> Option<&'static str> {
    Lang::from_key(key).map(Lang::name)
}

/// Language + tags query used by the outline extractor, or `None` when the
/// language has no outline.
pub fn tags_for(key: &str) -> Option<(Language, &'static str)> {
    let lang = Lang::from_key(key)?;
    Some((lang.grammar(), lang.tags_text()?))
}

/// Whether files of `key` have an outline: a language with an outline
/// query, a component file, whose outline is its script's
/// ([`script_view`]), or a document, whose outline is its passages
/// ([`crate::passages`]).
pub fn has_outline(key: &str) -> bool {
    tags_for(key).is_some()
        || matches!(key, "vue" | "svelte" | "astro")
        || Lang::from_key(key).is_some_and(Lang::is_document)
}

/// Whether `key` is a language of code — what the symbol index, the call
/// graph and Explain read — rather than a stylesheet, a page or data, whose
/// outline is for reading that file (a stylesheet's rules, a JSON file's
/// keys), not symbols for the project's.
pub fn is_code(key: &str) -> bool {
    has_outline(key)
        && !matches!(
            key,
            "json" | "yaml" | "toml" | "css" | "scss" | "less" | "html"
        )
}

/// Bare tree-sitter grammar for a language key, for callers that run their own
/// queries (e.g. the import extractor).
pub fn language_for(key: &str) -> Option<Language> {
    Lang::from_key(key).map(Lang::grammar)
}

/// Parse `source` with `lang`'s grammar. Blocking; run off the UI thread.
/// Callers that need several facts about one file parse it ONCE with this and
/// hand the tree to each extractor.
pub fn parse(source: &str, lang: Lang) -> Option<Tree> {
    PARSES.with(|n| n.set(n.get() + 1));
    let mut parser = Parser::new();
    parser.set_language(&lang.grammar()).ok()?;
    // A C++ class's export macro (`class SPDLOG_API logger {`) read as its
    // name made the class a function and its members no class's: parsed
    // as blanks, every byte where it was, so the text the tree's ranges
    // point into is the source's own.
    // Kotlin's soft keywords used as names and its newer syntax, which the
    // grammar reads as errors that swallow whole classes: read the same
    // way, rewritten to what it reads, every byte where it was.
    let readable = match lang {
        Lang::Cpp => without_export_macros(source, false),
        Lang::C => without_export_macros(source, true),
        Lang::Kotlin => kotlin_readable(source),
        Lang::Dart => dart_readable(source),
        // Read with no tree ([`Lang::grammar`]).
        Lang::Latex | Lang::Bibtex => Some(String::new()),
        _ => None,
    };
    match readable {
        Some(blanked) => parser.parse(&blanked, None),
        None => parser.parse(source, None),
    }
}

/// `source` as the Dart grammar reads it, or `None` where it reads it as
/// written: a call through a null assertion (`handler!(request)`,
/// `onTap!()`), which the grammar reads as an error, with its `!` read as a
/// space — every byte where it was.
pub(crate) fn dart_readable(source: &str) -> Option<String> {
    let bytes = source.as_bytes();
    let mut out: Option<Vec<u8>> = None;
    for (at, _) in source.match_indices("!(") {
        let before = at.checked_sub(1).map(|b| bytes[b]);
        if before.is_some_and(|c| c == b'_' || c == b')' || c == b']' || c.is_ascii_alphanumeric())
        {
            out.get_or_insert_with(|| bytes.to_vec())[at] = b' ';
        }
    }
    out.map(|o| String::from_utf8(o).unwrap_or_else(|_| source.to_string()))
}

/// `source` as the Kotlin grammar reads it, or `None` where it reads it as
/// written: each rewrite keeps every byte's place (and the names the tree
/// points to are the source's own), so a file it would read as an error
/// from one line on — a class's members as top-level functions, the class
/// lost — is read whole.
/// - `where` as a name (`where = predicate`, `where?.let { … }`), not a
///   type parameter's constraint (`where T : Comparable<T>`);
/// - `get` as a function's name — an infix one after a block (`insert {
///   … } get Users.id`), a call with arguments or a lambda (`get("/users")
///   { … }` after a property's line), a label (`return@get`) — not a
///   getter;
/// - `suspend { … }`, the function that makes a suspending lambda, not the
///   modifier;
/// - a `when` branch's guard (`is Join if dialect is H2 ->`, Kotlin 2.1),
///   read as one more condition;
/// - a multi-dollar string (`$$"${spring.show-sql}"`, Kotlin 2.2), read as
///   a plain one;
/// - context parameters (`context(_: Scope)` before a declaration);
/// - `dynamic` as a name (`dynamic()`, a route's), and an annotation on its
///   own line over a getter (`@OptIn(…)` then `get() = …`);
/// - a primary constructor on the line after its class's name (`public
///   class Options` then `private constructor(`), in another class's body.
pub(crate) fn kotlin_readable(source: &str) -> Option<String> {
    let bytes = source.as_bytes();
    let mut out = bytes.to_vec();
    let mut changed = false;
    let word = |c: u8| c == b'_' || c.is_ascii_alphanumeric();
    let word_at = |at: usize, w: &str| {
        source[at..].starts_with(w)
            && (at == 0 || !word(bytes[at - 1]))
            && bytes.get(at + w.len()).is_none_or(|&c| !word(c))
    };
    let mut put = |out: &mut Vec<u8>, at: usize, text: &[u8]| {
        out[at..at + text.len()].copy_from_slice(text);
        changed = true;
    };
    for (at, _) in source.match_indices("where") {
        if !word_at(at, "where") {
            continue;
        }
        // A constraint: a name, then `:` (not `::`).
        let rest = source[at + 5..].trim_start();
        let name_len = rest.bytes().take_while(|&c| word(c)).count();
        let after = rest[name_len..].trim_start();
        if name_len > 0 && after.starts_with(':') && !after.starts_with("::") {
            continue;
        }
        put(&mut out, at, b"wherE");
    }
    for (at, _) in source.match_indices("get") {
        if !word_at(at, "get") {
            continue;
        }
        // A label of the name: `return@get` in a route's `get { … }`.
        if at >= 2 && bytes[at - 1] == b'@' && word(bytes[at - 2]) {
            put(&mut out, at, b"gex");
            continue;
        }
        // A call of a function of the name — with arguments or a lambda
        // (`get("/users") { … }`, `get { … }`), which no getter takes (a
        // getter is `get()`): after a property's line it was read as its.
        let next = source[at + 3..].trim_start_matches([' ', '\t']);
        if next.starts_with('{')
            || (next.starts_with('(') && !next[1..].trim_start().starts_with(')'))
        {
            put(&mut out, at, b"gex");
            continue;
        }
        let before = source[..at].trim_end_matches([' ', '\t']);
        let gap = &source[at + 3..];
        if before.ends_with('}')
            && gap.starts_with([' ', '\t'])
            && !gap
                .trim_start_matches([' ', '\t'])
                .starts_with(['=', '{', '\n', '\r'])
        {
            put(&mut out, at, b"gex");
        }
    }
    // (`dynamic`, Kotlin/JS's type, a function's name on the JVM.)
    for (at, _) in source.match_indices("dynamic") {
        if word_at(at, "dynamic") {
            put(&mut out, at, b"dynamiC");
        }
    }
    for (at, _) in source.match_indices("suspend") {
        if word_at(at, "suspend")
            && source[at + 7..]
                .trim_start_matches([' ', '\t'])
                .starts_with('{')
        {
            put(&mut out, at, b"suspenX");
        }
    }
    // A primary constructor on the line after its class's name (`public
    // class Options` then `private constructor(`): in a class's body the
    // grammar reads it as a secondary constructor of the class around, and
    // the rest of that class as an error. Read on the class's line — the
    // newline between moved to the next line's indent, so every line after
    // is the line it was.
    let starts: Vec<usize> = std::iter::once(0)
        .chain(source.match_indices('\n').map(|(at, _)| at + 1))
        .filter(|&at| at < source.len())
        .collect();
    for w in starts.windows(3) {
        let (header, ctor, next) = (w[0], w[1], w[2]);
        let header_text = source[header..ctor - 1].trim();
        let ctor_text = source[ctor..next - 1].trim();
        let mut head = header_text;
        loop {
            let before = head;
            for m in [
                "public ",
                "private ",
                "internal ",
                "protected ",
                "open ",
                "abstract ",
                "data ",
                "sealed ",
                "inner ",
                "final ",
            ] {
                head = head.strip_prefix(m).unwrap_or(head);
            }
            if head == before {
                break;
            }
        }
        let mut ctor_head = ctor_text;
        while let Some(rest) = ["private ", "internal ", "protected ", "public "]
            .iter()
            .find_map(|m| ctor_head.strip_prefix(m))
        {
            ctor_head = rest;
        }
        let class_header = head.starts_with("class ")
            && !header_text.ends_with(['{', '(', ',', ':', '='])
            && !header_text.contains("//");
        if class_header
            && ctor_head.starts_with("constructor(")
            && bytes[next] == b' '
            && bytes[ctor - 1] == b'\n'
        {
            put(&mut out, ctor - 1, b" ");
            put(&mut out, next, b"\n");
        }
    }
    // Lines: a guard's `if`, a context's parameters.
    let mut line_start = 0;
    for line in source.split_inclusive('\n') {
        let indent = line.len() - line.trim_start().len();
        let text = line.trim_start();
        if (text.starts_with("is ") || text.starts_with("!is "))
            && let Some(guard) = text[..text.find("->").unwrap_or(text.len())].find(" if ")
        {
            put(&mut out, line_start + indent + guard, b",   ");
        }
        // An annotation on its own line over a getter or setter.
        if text.starts_with('@')
            && !text.trim_end().ends_with(['(', ','])
            && let Some(next) = source[line_start + line.len()..]
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
            && [
                "get(",
                "get ",
                "set(",
                "set ",
                "private set",
                "protected set",
                "internal set",
            ]
            .iter()
            .any(|k| next.starts_with(k) || next == k.trim_end())
        {
            let start = line_start + indent;
            let end = line_start + line.trim_end().len();
            put(&mut out, start, &vec![b' '; end - start]);
        }
        line_start += line.len();
    }
    // Context parameters: before a declaration (`context(_: Scope) fun …`)
    // or a function type (`block: context(Scope) T.() -> Unit`) — not a
    // call of a function of the name (`context(scope) { … }`).
    for (at, _) in source.match_indices("context(") {
        if !word_at(at, "context")
            || source[..at].trim_end().ends_with('.')
            || source[..at].trim_end().ends_with("fun")
        {
            continue;
        }
        let open = at + "context".len();
        let mut depth = 0i32;
        let close = source[open..].char_indices().find_map(|(k, c)| {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(open + k);
                    }
                }
                _ => {}
            }
            None
        });
        let Some(close) = close else {
            continue;
        };
        let after = &source[close + 1..];
        let next = after.trim_start();
        let same_line = !after[..after.len() - next.len()].contains('\n');
        let declares = next.starts_with('@')
            || next.starts_with("context(")
            || [
                "fun ",
                "val ",
                "var ",
                "class ",
                "object ",
                "interface ",
                "private ",
                "public ",
                "internal ",
                "protected ",
                "suspend ",
                "inline ",
                "override ",
                "operator ",
                "infix ",
                "abstract ",
                "open ",
                "data ",
                "sealed ",
            ]
            .iter()
            .any(|k| next.starts_with(k));
        let a_type = same_line && next.starts_with(|c: char| c.is_ascii_uppercase() || c == '(');
        if declares || a_type {
            let blank: Vec<u8> = bytes[at..=close]
                .iter()
                .map(|&c| if c == b'\n' { b'\n' } else { b' ' })
                .collect();
            put(&mut out, at, &blank);
        }
    }
    // Multi-dollar strings: their dollars blanked, the string read plain.
    let mut i = 0;
    while let Some(found) = source[i..].find("$$") {
        let at = i + found;
        let dollars = source[at..].bytes().take_while(|&c| c == b'$').count();
        let open = at + dollars;
        i = open;
        // (Not a plain string's closing quote: an odd count of quotes
        // before it on its line.)
        let line_from = source[..at].rfind('\n').map_or(0, |n| n + 1);
        let quotes = {
            let line = &bytes[line_from..at];
            (0..line.len())
                .filter(|&k| line[k] == b'"' && (k == 0 || line[k - 1] != b'\\'))
                .count()
        };
        if !source[open..].starts_with('"') || quotes % 2 == 1 || (at > 0 && word(bytes[at - 1])) {
            continue;
        }
        let raw = source[open..].starts_with("\"\"\"");
        let body = open + if raw { 3 } else { 1 };
        let end = if raw {
            source[body..].find("\"\"\"").map(|e| body + e)
        } else {
            let mut k = body;
            let mut end = None;
            while k < bytes.len() && bytes[k] != b'\n' {
                match bytes[k] {
                    b'\\' => k += 1,
                    b'"' => {
                        end = Some(k);
                        break;
                    }
                    _ => {}
                }
                k += 1;
            }
            end
        };
        let Some(end) = end else {
            continue;
        };
        put(&mut out, at, &vec![b' '; dollars]);
        for k in body..end {
            if bytes[k] == b'$' {
                out[k] = b' ';
            }
        }
        i = end;
    }
    // (Every rewrite is ASCII over ASCII: still UTF-8.)
    changed.then(|| String::from_utf8(out).unwrap_or_else(|_| source.to_string()))
}

/// `source` with each export macro between `class`, `struct` or `union`
/// and the type's name blanked — an all-capitals word (`SPDLOG_API`,
/// `Q_CORE_EXPORT`, `FMT_API`) a name, a base list or a body follows —
/// or `None` where there is none.
fn without_export_macros(source: &str, c: bool) -> Option<String> {
    let bytes = source.as_bytes();
    let word = |c: u8| c == b'_' || c.is_ascii_alphanumeric();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for keyword in ["class ", "struct ", "union "] {
        for (at, _) in source.match_indices(keyword) {
            if at > 0 && word(bytes[at - 1]) {
                continue;
            }
            let mut i = at + keyword.len();
            while i < bytes.len() && bytes[i] == b' ' {
                i += 1;
            }
            let start = i;
            while i < bytes.len() && word(bytes[i]) {
                i += 1;
            }
            let macro_word = &source[start..i];
            let capitals = macro_word.len() > 2
                && macro_word
                    .bytes()
                    .all(|c| c == b'_' || c.is_ascii_uppercase() || c.is_ascii_digit())
                && macro_word.bytes().any(|c| c == b'_');
            if !capitals {
                continue;
            }
            // A name follows it, then a base list, `final` or a body.
            let mut j = i;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            let name_start = j;
            while j < bytes.len() && word(bytes[j]) {
                j += 1;
            }
            if j == name_start {
                continue;
            }
            let rest = source[j..].trim_start();
            if rest.starts_with(['{', ':']) || rest.starts_with("final") || rest.starts_with('<') {
                spans.push((start, i));
            }
        }
    }
    // A function's specifier macros before its type, at a line's start
    // (`SPDLOG_INLINE std::shared_ptr<logger> get(…)`, `FMT_CONSTEXPR20
    // FMT_INLINE auto size() const`): blanked too, a word following each.
    let mut line_start = 0;
    for line in source.split_inclusive('\n') {
        let mut i = line_start + (line.len() - line.trim_start().len());
        // (After a template's header on the line: `template <typename...
        // T> FMT_CONSTEXPR void ignore_unused(…)`.)
        if let Some(header) = line.trim_start().strip_prefix("template")
            && header.trim_start().starts_with('<')
        {
            let mut depth = 0usize;
            let open = line.len() - header.len();
            for (k, c) in line[open..].char_indices() {
                match c {
                    '<' => depth += 1,
                    '>' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            let after = open + k + 1;
                            let skip = line[after..].len() - line[after..].trim_start().len();
                            i = line_start + after + skip;
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
        loop {
            let start = i;
            while i < bytes.len() && word(bytes[i]) {
                i += 1;
            }
            let w = &source[start..i];
            let capitals = w.len() > 2
                && w.bytes()
                    .all(|c| c == b'_' || c.is_ascii_uppercase() || c.is_ascii_digit())
                && w.bytes().any(|c| c == b'_')
                && w.bytes().next().is_some_and(|c| c.is_ascii_uppercase());
            if !capitals || i >= bytes.len() || bytes[i] != b' ' {
                break;
            }
            let mut j = i;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            // A type or a name follows (not `(`, `=` or `;`: a macro's call
            // or a value).
            if j >= bytes.len() || !(word(bytes[j]) || bytes[j] == b':') {
                break;
            }
            // In C, a type and then a name: a word the name follows at once
            // is the type itself (flex's `YY_BUFFER_STATE yy_scan_string(…)`).
            if c {
                let mut k = j;
                while k < bytes.len() && word(bytes[k]) {
                    k += 1;
                }
                let after = source[k..].trim_start_matches([' ', '\t']);
                // (Lua's `LUA_API int (lua_gettop) (lua_State *L)`: a
                // keyword's a type all the same.)
                let keyword = matches!(
                    &source[j..k],
                    "void"
                        | "char"
                        | "short"
                        | "int"
                        | "long"
                        | "float"
                        | "double"
                        | "signed"
                        | "unsigned"
                        | "const"
                        | "volatile"
                        | "static"
                        | "inline"
                        | "extern"
                        | "struct"
                        | "union"
                        | "enum"
                        | "bool"
                        | "_Bool"
                        | "size_t"
                );
                if !keyword && after.starts_with(['(', ';', '=', ',', '[']) {
                    break;
                }
            }
            spans.push((start, i));
            i = j;
        }
        line_start += line.len();
    }
    // A macro between `if` and its condition (`if FMT_CONSTEXPR20
    // (need_copy<T>::value)`, `constexpr` where the standard has it): the
    // condition after it is the `if`'s.
    for (at, _) in source.match_indices("if ") {
        if at > 0 && word(bytes[at - 1]) {
            continue;
        }
        let start =
            at + 3 + (source[at + 3..].len() - source[at + 3..].trim_start_matches(' ').len());
        let mut end = start;
        while end < bytes.len() && word(bytes[end]) {
            end += 1;
        }
        let w = &source[start..end];
        let capitals = w.len() > 2
            && w.bytes()
                .all(|c| c == b'_' || c.is_ascii_uppercase() || c.is_ascii_digit())
            && w.bytes().any(|c| c == b'_')
            && w.bytes().next().is_some_and(|c| c.is_ascii_uppercase());
        if capitals && source[end..].trim_start_matches(' ').starts_with('(') {
            spans.push((start, end));
        }
    }
    // A macro standing alone on its line before a declaration
    // (`SPDLOG_NAMESPACE_BEGIN` above `class SPDLOG_API logger {`,
    // `FMT_BEGIN_NAMESPACE`): the namespace it opens is no type of the
    // class's — read so, the class was a function's return type and its
    // members no class's. (An enumerator stands alone only before `}` or
    // another.)
    let lines: Vec<(usize, &str)> = {
        let mut at = 0;
        source
            .split_inclusive('\n')
            .map(|line| {
                let start = at;
                at += line.len();
                (start, line)
            })
            .collect()
    };
    const DECLARATION: &[&str] = &[
        "class ",
        "struct ",
        "union ",
        "namespace ",
        "template",
        "enum ",
        "typedef ",
        "using ",
        "inline ",
        "static ",
        "extern ",
        "constexpr ",
        "#",
    ];
    // So is a macro called alone on its line with no `;` before one
    // (`FMT_PRAGMA_GCC(push_options)`, `FMT_PRAGMA_MSVC(warning(disable :
    // 4702))`): a statement of the preprocessor's, no C++ the grammar reads.
    // (`TEST(Cart, Adds)` has its body after it.)
    let capitals = |w: &str| {
        w.len() > 2
            && w.bytes()
                .all(|c| c == b'_' || c.is_ascii_uppercase() || c.is_ascii_digit())
            && w.bytes().any(|c| c == b'_')
            && w.bytes().next().is_some_and(|c| c.is_ascii_uppercase())
    };
    let alone = |w: &str| -> bool {
        if capitals(w) {
            return true;
        }
        let Some((name, rest)) = w.split_once('(') else {
            return false;
        };
        if !capitals(name) || !w.ends_with(')') {
            return false;
        }
        let mut depth = 1i32;
        for c in rest.chars() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
        }
        depth == 0
    };
    for (n, &(start, line)) in lines.iter().enumerate() {
        let w = line.trim();
        if !alone(w) || line.trim_end().ends_with('\\') {
            continue;
        }
        // (Past comments: a doc comment's `/**`, `*` and `*/` lines.)
        let next = lines[n + 1..].iter().map(|(_, l)| l.trim()).find(|l| {
            !l.is_empty() && !l.starts_with("//") && !l.starts_with("/*") && !l.starts_with('*')
        });
        if next.is_none_or(|l| DECLARATION.iter().any(|d| l.starts_with(d)) || alone(l)) {
            let at = start + (line.len() - line.trim_start().len());
            spans.push((at, at + w.len()));
        }
    }
    spans.extend(annotation_macros(source));
    spans.extend(preprocessor_branches(source, c));
    if spans.is_empty() {
        return None;
    }
    let mut out = source.as_bytes().to_vec();
    for (start, end) in spans {
        // (A macro's arguments across lines keep their line breaks: every
        // line where it was.)
        for b in &mut out[start..end] {
            if !matches!(*b, b'\n' | b'\r') {
                *b = b' ';
            }
        }
    }
    String::from_utf8(out).ok()
}

/// The spans of C and C++ preprocessor text the grammar cannot read as
/// written, to read as the preprocessor leaves one way of it:
///
/// - of an `#if` group whose branches leave its braces unbalanced (`#ifdef
///   X` / `if (a) {` / `#else` / `if (b) {` / `#endif`, each opening the one
///   block closed after), every branch but the first (but the last, of an
///   `#if 0`);
/// - of a group of parameter lists, a K&R one and an ANSI one (`#ifdef
///   KR_headers` / `(s00, se) char *s00; …` / `#else` / `(const char *s00,
///   …)`), every one but the first with no `;`;
/// - of a group of a statement's heads (`#ifdef _WIN32` / `if
///   (localtime_s(…))` / `#else` / `if (localtime_r(…) == NULL)` /
///   `#endif`, its body after), every one but the first;
/// - in a C file, a `__cplusplus` test's C++ branch (`extern "C" {`);
/// - a `#define` inside a function's body, its continued lines too (`#define
///   GET_ARG_NUMERIC(val, len) do { … } while (0)`).
///
/// Read whole, each made the function it is in end there, or none at all.
/// A group read one way loses its directives too (its kept branch read as
/// the code around it, a block it opens closed by another group's); every
/// other group is left as written, and an `#include` in a branch kept
/// still names its file.
fn preprocessor_branches(source: &str, c: bool) -> Vec<(usize, usize)> {
    struct Branch {
        start: usize,
        end: usize,
        delta: i32,
        // Its parentheses' too: a branch of a call's head (`#if V < 503` /
        // `lua_pushnumber(L,` / `#else` / `lua_pushinteger(L,` / `#endif`).
        parens: i32,
        code: String,
    }
    struct Group {
        dead_first: bool,
        // C's reading of a `__cplusplus` test: its first branch C++'s
        // (`#ifdef __cplusplus`), or its others (`#ifndef`).
        cplusplus: Option<bool>,
        branches: Vec<Branch>,
        // The group's own directives' lines, `[from, to)` each.
        directives: Vec<(usize, usize)>,
    }
    // The lines, with where each starts.
    let mut lines: Vec<(usize, &str)> = Vec::new();
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        lines.push((at, line));
        at += line.len();
    }
    // A line's braces outside comments, strings and characters.
    let mut in_comment = false;
    let mut braces = |line: &str| -> (i32, i32, String) {
        let bytes = line.as_bytes();
        let mut delta = 0;
        let mut parens = 0;
        let mut code = String::new();
        let mut i = 0;
        while i < bytes.len() {
            let c = bytes[i];
            if in_comment {
                if c == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    in_comment = false;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            match c {
                b'/' if bytes.get(i + 1) == Some(&b'/') => break,
                b'/' if bytes.get(i + 1) == Some(&b'*') => {
                    in_comment = true;
                    i += 2;
                    continue;
                }
                b'"' | b'\'' => {
                    let quote = c;
                    i += 1;
                    while i < bytes.len() && bytes[i] != quote {
                        if bytes[i] == b'\\' {
                            i += 1;
                        }
                        i += 1;
                    }
                    code.push(' ');
                }
                b'{' => delta += 1,
                b'}' => delta -= 1,
                b'(' => parens += 1,
                b')' => parens -= 1,
                _ => {}
            }
            if c != b'"' && c != b'\'' {
                code.push(c as char);
            }
            i += 1;
        }
        (delta, parens, code)
    };
    fn directive(line: &str) -> Option<(&str, &str)> {
        let rest = line.trim_start().strip_prefix('#')?.trim_start();
        let end = rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        Some((&rest[..end], rest[end..].trim()))
    }
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let blank = |spans: &mut Vec<(usize, usize)>, from: usize, to: usize| {
        if from < to {
            spans.push((lines[from].0, lines[to - 1].0 + lines[to - 1].1.len()));
        }
    };
    let mut stack: Vec<Group> = Vec::new();
    let mut depth = 0i32;
    let mut n = 0;
    while n < lines.len() {
        let (_, line) = lines[n];
        // A directive's continued lines are its own.
        let mut last = n;
        while lines[last].1.trim_end().ends_with('\\') && last + 1 < lines.len() {
            last += 1;
        }
        if let Some((word, rest)) = directive(line) {
            match word {
                "if" | "ifdef" | "ifndef" => {
                    let names_cplusplus = rest == "__cplusplus"
                        || (word == "if"
                            && !rest.contains("&&")
                            && !rest.contains("||")
                            && (rest.trim_start_matches('!').trim() == "defined(__cplusplus)"
                                || rest.trim_start_matches('!').trim() == "defined __cplusplus"));
                    let negated = word == "ifndef" || rest.starts_with('!');
                    stack.push(Group {
                        dead_first: word == "if" && matches!(rest, "0" | "(0)"),
                        cplusplus: (c && names_cplusplus).then_some(!negated),
                        branches: vec![Branch {
                            start: last + 1,
                            end: last + 1,
                            delta: 0,
                            parens: 0,
                            code: String::new(),
                        }],
                        directives: vec![(n, last + 1)],
                    })
                }
                "elif" | "else" => {
                    if let Some(group) = stack.last_mut() {
                        if let Some(open) = group.branches.last_mut() {
                            open.end = n;
                        }
                        group.branches.push(Branch {
                            start: last + 1,
                            end: last + 1,
                            delta: 0,
                            parens: 0,
                            code: String::new(),
                        });
                        group.directives.push((n, last + 1));
                    }
                }
                "endif" => {
                    if let Some(mut group) = stack.pop() {
                        if let Some(open) = group.branches.last_mut() {
                            open.end = n;
                        }
                        group.directives.push((n, last + 1));
                        let branches = &group.branches;
                        let unbalanced = branches.iter().any(|b| b.delta != 0 || b.parens != 0);
                        let lists = branches.len() > 1
                            && branches
                                .iter()
                                .all(|b| b.code.trim_start().starts_with('('));
                        // (A statement's heads, its body after the group:
                        // `#ifdef _WIN32` / `if (localtime_s(tm, &sse))` /
                        // `#else` / `if (localtime_r(&sse, tm) == NULL)`.)
                        let heads = branches.len() > 1
                            && branches.iter().all(|b| {
                                let code = b.code.trim();
                                let word = code
                                    .split(|c: char| !c.is_ascii_alphabetic())
                                    .next()
                                    .unwrap_or("");
                                matches!(word, "if" | "while" | "for" | "switch")
                                    && code.ends_with(')')
                            });
                        // The branch read, or none (`usize::MAX - 1`, a C
                        // file's `#ifdef __cplusplus` of no `#else`); the
                        // group left as written where it reads whole.
                        const NONE: usize = usize::MAX - 1;
                        let keep = if let Some(first_is_cpp) = group.cplusplus {
                            match (first_is_cpp, branches.len()) {
                                (true, 1) => NONE,
                                (true, _) => 1,
                                (false, _) => 0,
                            }
                        } else if unbalanced || heads {
                            if group.dead_first {
                                branches.len() - 1
                            } else {
                                0
                            }
                        } else if lists {
                            branches
                                .iter()
                                .position(|b| !b.code.contains(';'))
                                .unwrap_or(0)
                        } else {
                            usize::MAX
                        };
                        let kept_delta = match keep {
                            usize::MAX => branches[0].delta,
                            NONE => 0,
                            k => branches[k].delta,
                        };
                        if keep != usize::MAX {
                            for (i, b) in branches.iter().enumerate() {
                                if i != keep {
                                    blank(&mut spans, b.start, b.end);
                                }
                            }
                            // (Its directives too: what it keeps reads as
                            // the code around it, its braces theirs.)
                            for &(from, to) in &group.directives {
                                blank(&mut spans, from, to);
                            }
                        }
                        // What the kept branch opens and closes is its
                        // enclosing branch's, or the file's.
                        match stack.last_mut().and_then(|g| g.branches.last_mut()) {
                            Some(parent) => parent.delta += kept_delta,
                            None => depth += kept_delta,
                        }
                    }
                }
                // A `#define` within a function's body.
                "define" if depth + stack.iter().map(|g| g.branches[0].delta).sum::<i32>() > 0 => {
                    blank(&mut spans, n, last + 1);
                }
                _ => {}
            }
            n = last + 1;
            continue;
        }
        let (delta, parens, code) = braces(line);
        match stack.last_mut().and_then(|g| g.branches.last_mut()) {
            Some(branch) => {
                branch.delta += delta;
                branch.parens += parens;
                if branch.code.len() < 200 {
                    branch.code.push_str(&code);
                }
            }
            None => depth += delta,
        }
        n += 1;
    }
    spans
}

/// The spans of the annotation macros after a C or C++ function's
/// parameter list — thread-safety's (`GTEST_LOCK_EXCLUDED_(mutex_)`,
/// `ABSL_LOCKS_EXCLUDED(mu_)`), a `noexcept`'s stand-in (`SPDLOG_NOEXCEPT`),
/// an attribute's (`REDISMODULE_ATTR`) — past the qualifiers there (`const`,
/// `noexcept`, `override`), and before its body, its `;`, `= 0`, an
/// initializer list or a trailing return type: read as the function's
/// name, they made it none or the macro's. A control statement's
/// condition (`if (x) LOG(y);`), a macro's own call (`CONF_HANDLE_BOOL(…)`
/// before another) and a preprocessor line are no list.
fn annotation_macros(source: &str) -> Vec<(usize, usize)> {
    let bytes = source.as_bytes();
    let word = |c: u8| c == b'_' || c.is_ascii_alphanumeric();
    let capitals = |w: &str| {
        w.len() > 2
            && w.bytes()
                .all(|c| c == b'_' || c.is_ascii_uppercase() || c.is_ascii_digit())
            && w.bytes().any(|c| c == b'_')
            && w.bytes().next().is_some_and(|c| c.is_ascii_uppercase())
    };
    let skip_space = |mut i: usize| {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        i
    };
    // Past a balanced `(…)` at `i`, if one is there.
    let past_group = |i: usize| -> Option<usize> {
        if bytes.get(i) != Some(&b'(') {
            return None;
        }
        let mut depth = 0i32;
        for (k, &c) in bytes[i..].iter().enumerate() {
            match c {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i + k + 1);
                    }
                }
                // (No macro's arguments: a statement's, a block's.)
                b';' | b'{' | b'}' => return None,
                _ => {}
            }
        }
        None
    };
    let mut spans = Vec::new();
    for (close, _) in source.match_indices(')') {
        // The list's opening, and the name before it.
        let mut depth = 0i32;
        let mut open = None;
        for k in (0..=close).rev() {
            match bytes[k] {
                b')' => depth += 1,
                b'(' => {
                    depth -= 1;
                    if depth == 0 {
                        open = Some(k);
                        break;
                    }
                }
                b';' | b'{' | b'}' => break,
                _ => {}
            }
        }
        let Some(open) = open else {
            continue;
        };
        let mut end = open;
        while end > 0 && bytes[end - 1] == b' ' {
            end -= 1;
        }
        let mut start = end;
        while start > 0 && word(bytes[start - 1]) {
            start -= 1;
        }
        let name = &source[start..end];
        // (A macro's own call is no function's list: jemalloc's
        // `CONF_HANDLE_BOOL(…)` lines, one after another with no `;`.)
        if name.is_empty()
            || capitals(name)
            || name.bytes().next().is_some_and(|c| c.is_ascii_digit())
            || matches!(
                name,
                "if" | "while"
                    | "for"
                    | "switch"
                    | "catch"
                    | "return"
                    | "sizeof"
                    | "alignof"
                    | "decltype"
                    | "noexcept"
                    | "static_assert"
                    | "defined"
                    | "throw"
            )
        {
            continue;
        }
        // (No preprocessor line's: `#define F(x) G(x) {`.)
        let line = source[..close].rfind('\n').map_or(0, |i| i + 1);
        if source[line..close].trim_start().starts_with('#')
            || source[..line].trim_end_matches('\n').ends_with('\\')
        {
            continue;
        }
        let mut i = skip_space(close + 1);
        let mut found: Vec<(usize, usize)> = Vec::new();
        loop {
            let from = i;
            while i < bytes.len() && word(bytes[i]) {
                i += 1;
            }
            let w = &source[from..i];
            match w {
                "const" | "volatile" | "override" | "final" | "mutable" => {
                    i = skip_space(i);
                    continue;
                }
                "noexcept" | "throw" => {
                    let after = skip_space(i);
                    i = skip_space(past_group(after).unwrap_or(after));
                    continue;
                }
                _ if capitals(w) => {
                    let after = skip_space(i);
                    let end = past_group(after).unwrap_or(i);
                    found.push((from, end));
                    i = skip_space(end);
                    continue;
                }
                "" if matches!(bytes.get(i), Some(b'&')) => {
                    while matches!(bytes.get(i), Some(b'&')) {
                        i += 1;
                    }
                    i = skip_space(i);
                    continue;
                }
                "" => {}
                _ => {
                    found.clear();
                }
            }
            break;
        }
        if found.is_empty() {
            continue;
        }
        let rest = &source[i.min(source.len())..];
        let ends = rest.starts_with(['{', ';', '='])
            || rest.starts_with("->")
            || (rest.starts_with(':') && !rest.starts_with("::"));
        if ends {
            spans.extend(found);
        }
    }
    spans
}

thread_local! {
    /// Parses [`parse`] has run on this thread (see [`parses_on_this_thread`]).
    static PARSES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many times [`parse`] has run on the calling thread: a cost meter for
/// the tests that pin how often a pass parses each file. The project call
/// graph used to parse every file again right after the symbol index had; a
/// count, unlike a timing, cannot pass by luck on a fast machine or fail on a
/// loaded one. Per thread, so tests running side by side never see each
/// other's parses. Public for the other crates' tests (a `cfg(test)` item is
/// invisible to them); nothing in a production path reads it, and keeping it
/// costs one thread-local add per parse.
#[doc(hidden)]
pub fn parses_on_this_thread() -> u64 {
    PARSES.with(std::cell::Cell::get)
}

/// Why a per-language query is unavailable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryError {
    /// The language has no such query (JSON has no outline, …).
    Unsupported,
    /// The query failed to compile against the grammar. A test compiles every
    /// shipped query, so this means a grammar bump broke one — reported once
    /// on stderr when first hit, never retried.
    Invalid(String),
}

impl std::fmt::Display for QueryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            QueryError::Unsupported => f.write_str("not supported for this language"),
            QueryError::Invalid(e) => write!(f, "query does not compile: {e}"),
        }
    }
}

/// A per-language cache of compiled queries. Each query compiles at most once
/// per process — they used to be recompiled on every call, i.e. for every
/// file of every scan — and a failure is remembered, reported once, and
/// returned as an error rather than silently producing an empty result.
pub(crate) struct QueryCache {
    what: &'static str,
    slots: [OnceLock<Result<Query, QueryError>>; LANG_COUNT],
}

impl QueryCache {
    pub(crate) const fn new(what: &'static str) -> Self {
        QueryCache {
            what,
            slots: [const { OnceLock::new() }; LANG_COUNT],
        }
    }

    /// The compiled query for `lang`, compiling `text` on first use.
    /// `text` returns `None` when the language has no such query.
    pub(crate) fn get(
        &'static self,
        lang: Lang,
        text: impl FnOnce() -> Option<&'static str>,
    ) -> Result<&'static Query, QueryError> {
        self.slots[lang as usize]
            .get_or_init(|| {
                let text = text().ok_or(QueryError::Unsupported)?;
                Query::new(&lang.grammar(), text).map_err(|e| {
                    eprintln!(
                        "clew: the {} {} query does not compile: {e}",
                        lang.name(),
                        self.what
                    );
                    QueryError::Invalid(e.to_string())
                })
            })
            .as_ref()
            .map_err(Clone::clone)
    }
}

/// The compiled outline (tags) query for `lang`.
pub fn tags_query(lang: Lang) -> Result<&'static Query, QueryError> {
    static TAGS: QueryCache = QueryCache::new("outline");
    TAGS.get(lang, || lang.tags_text())
}

/// The highlight configuration for `lang`, built at most once per process;
/// a failure is cached (and reported once) instead of being retried on every
/// file open.
fn config_for(lang: Lang) -> Option<&'static HighlightConfiguration> {
    static CONFIGS: [OnceLock<Result<HighlightConfiguration, String>>; LANG_COUNT] =
        [const { OnceLock::new() }; LANG_COUNT];
    CONFIGS[lang as usize]
        .get_or_init(|| {
            let query = rename_captures(&lang.highlight_parts().concat(), lang.capture_names());
            let injections = lang.injection_parts().concat();
            HighlightConfiguration::new(lang.grammar(), lang.name(), &query, &injections, "")
                .map(|mut config| {
                    config.configure(HIGHLIGHT_NAMES);
                    config
                })
                .map_err(|e| {
                    eprintln!(
                        "clew: the {} highlight query does not compile: {e}",
                        lang.name()
                    );
                    e.to_string()
                })
        })
        .as_ref()
        .ok()
}

/// Why `key` cannot be highlighted, or `None` when it can. Surfaces a broken
/// highlight query as an error rather than as silently uncolored text.
pub fn highlight_error(key: &str) -> Option<String> {
    let Some(lang) = Lang::from_key(key) else {
        return Some(format!("unknown language {key:?}"));
    };
    match config_for(lang) {
        Some(_) => None,
        None => Some(format!(
            "the {} highlight query does not compile",
            lang.name()
        )),
    }
}

/// Normalize a text fragment for display: strip CR, expand tabs, and draw a
/// character that would rearrange or end the line as U+FFFD, one for one,
/// so the columns stay those of the line's chars.
///
/// - A line break other than `\n` (a form feed, U+001C–U+001E, NEL, U+2028,
///   U+2029) ends the shaper's paragraph there: a code line is one row, and
///   what followed it was not drawn — code a file could hide in plain sight.
/// - A bidi embedding, override or isolate (U+202A–U+202E, U+2066–U+2069) and
///   the invisible direction marks reorder how the code around them reads
///   (the "Trojan Source" attack): shown, they cannot.
fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\r' => {}
            '\t' => out.push_str("    "),
            c if rearranges_text(c) => out.push('\u{FFFD}'),
            c => out.push(c),
        }
    }
    out
}

/// `text` — a file's name, say — with what would rearrange or end it
/// ([`rearranges_text`], `\n` and `\r` too) drawn as U+FFFD, one for one: a
/// name holding a direction override reads in another order than it is
/// (`evil\u{202E}txt.exe` showed as `evilexe.txt`), and one holding a line
/// break (`a.rs\nb.rs`, a valid file name) as two.
pub fn in_order(text: &str) -> std::borrow::Cow<'_, str> {
    let breaks = |c: char| rearranges_text(c) || matches!(c, '\n' | '\r');
    if !text.chars().any(breaks) {
        return std::borrow::Cow::Borrowed(text);
    }
    std::borrow::Cow::Owned(
        text.chars()
            .map(|c| if breaks(c) { '\u{FFFD}' } else { c })
            .collect(),
    )
}

/// A line of a file shown outside the code view — in a diff, a search or
/// reference preview — as the code view draws it ([`clean`]): its `\r`
/// dropped (the end of a CRLF line, or one in the middle that split the
/// line where the code view shows none), and what else would rearrange it
/// drawn as U+FFFD ([`in_order`]).
pub fn line_in_order(line: &str) -> std::borrow::Cow<'_, str> {
    match line.contains('\r') {
        true => std::borrow::Cow::Owned(in_order(&line.replace('\r', "")).into_owned()),
        false => in_order(line),
    }
}

/// Whether `c` ends a line of text where it stands (a mandatory break, `\n`
/// and `\r` aside) or steers the direction of the text around it — what
/// display text must not carry as itself (see [`clean`]).
pub fn rearranges_text(c: char) -> bool {
    matches!(
        c,
        '\u{0B}'
            | '\u{0C}'
            | '\u{1C}'..='\u{1E}'
            | '\u{85}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{061C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
    )
}

/// Split a source file into unstyled lines.
pub fn plain_lines(source: &str) -> Vec<HlLine> {
    source
        .lines()
        .map(|l| HlLine {
            spans: vec![(clean(l), None)],
        })
        .collect()
}

/// Highlight a source file into per-line styled spans.
/// Falls back to plain lines when the language is unknown or parsing fails.
/// A `"c"` source written in C++ is highlighted as C++ (see
/// [`Lang::for_source`]).
pub fn highlight_lines(source: &str, lang_key: Option<&'static str>) -> Vec<HlLine> {
    let Some(lang) = lang_key.and_then(|key| Lang::for_source(key, source)) else {
        return plain_lines(source);
    };
    match lang {
        Lang::Latex => return shaded(source, &crate::latex::shade(source)),
        Lang::Bibtex => return shaded(source, &crate::latex::shade_bibliography(source)),
        _ => {}
    }
    let Some(config) = config_for(lang) else {
        return plain_lines(source);
    };
    match lang {
        // One command at a time (see `crate::lean`): a command the grammar
        // cannot read would otherwise draw every line after it as one
        // expression.
        // Each read as the outline reads it (`crate::lean::readable`): an
        // attribute's arguments (`@[to_additive (attr := simp)]`) or an
        // instance's priority the grammar does not take, blanked for it —
        // the declaration's keyword and name were drawn as an expression's
        // words — and its text drawn as written. The notations the grammar
        // does not know are read as stand-ins it does
        // (`crate::lean::highlightable`), and what it still drew wrong
        // mended ([`lean_mended`]).
        Lang::Lean => crate::lean::commands(source)
            .into_iter()
            .flat_map(|range| {
                let command = &source[range];
                let readable = crate::lean::highlightable(command);
                highlight_read_as_snapped(command, &readable, config, true)
                    .map(lean_mended)
                    .unwrap_or_else(|| plain_lines(command))
            })
            .collect(),
        Lang::Astro => highlight_astro(source, config),
        // C and C++ read as `parse` reads them, their specifier and export
        // macros blanked ([`without_export_macros`]).
        Lang::C | Lang::Cpp => match without_export_macros(source, lang == Lang::C) {
            Some(readable) => highlight_read_as(source, &readable, config),
            None => highlight_with(source, config),
        }
        .unwrap_or_else(|| plain_lines(source)),
        Lang::Dart => match dart_readable(source) {
            Some(readable) => highlight_read_as(source, &readable, config),
            None => highlight_with(source, config),
        }
        .unwrap_or_else(|| plain_lines(source)),
        // Read as `parse` reads it ([`kotlin_readable`]): a `where = …` or
        // a `when` guard drew the rest of its class as one error.
        Lang::Kotlin => match kotlin_readable(source) {
            Some(readable) => highlight_read_as(source, &readable, config),
            None => highlight_with(source, config),
        }
        .unwrap_or_else(|| plain_lines(source)),
        // Its operators the grammar leaves no node for, drawn as the
        // others are ([`dafny_mended`]).
        Lang::Dafny => highlight_with(source, config)
            .map(dafny_mended)
            .unwrap_or_else(|| plain_lines(source)),
        _ => highlight_with(source, config).unwrap_or_else(|| plain_lines(source)),
    }
}

/// The index of the style named `name` in [`HIGHLIGHT_NAMES`].
pub(crate) fn style_id(name: &str) -> Option<u8> {
    let at = HIGHLIGHT_NAMES.iter().position(|n| *n == name)?;
    u8::try_from(at).ok()
}

/// `source` in the styles Clew's own readers give it ([`crate::latex`]), the
/// stretches that are another language's drawn as that language.
fn shaded(source: &str, shades: &crate::latex::Shades) -> Vec<HlLine> {
    let mut lines: Vec<HlLine> = Vec::new();
    let mut current = HlLine::default();
    let mut push = |lines: &mut Vec<HlLine>, mut text: &str, style: Option<u8>| {
        while let Some((head, tail)) = text.split_once('\n') {
            if !head.is_empty() {
                current.spans.push((clean(head), style));
            }
            lines.push(std::mem::take(&mut current));
            text = tail;
        }
        if !text.is_empty() {
            current.spans.push((clean(text), style));
        }
    };
    let mut styled = |lines: &mut Vec<HlLine>, from: usize, to: usize| {
        let mut at = from;
        for run in shades.styles[from..to].chunk_by(|a, b| a == b) {
            let style = (run[0] != crate::latex::PLAIN).then_some(run[0]);
            push(lines, &source[at..at + run.len()], style);
            at += run.len();
        }
    };
    let mut at = 0;
    for (code, lang) in &shades.code {
        if code.start < at {
            continue;
        }
        // Its lines whole: what is before its first and after its last is on
        // lines of the document's own.
        let Some(first) = source[code.clone()].find('\n') else {
            continue;
        };
        let start = code.start + first + 1;
        let end = code.start + source[code.clone()].rfind('\n').unwrap_or(first) + 1;
        styled(&mut lines, at, start);
        let mut inner = highlight_lines(&source[start..end], Some(lang.key()));
        inner.resize_with(source[start..end].matches('\n').count(), HlLine::default);
        lines.append(&mut inner);
        at = end;
    }
    styled(&mut lines, at, source.len());
    if !current.spans.is_empty() {
        lines.push(current);
    }
    lines
}

/// Dafny's highlighting with the signs its grammar reads in its scanner
/// drawn: `<`, `<=`, `<==>`, `&&`, `||`, `|`, `&`, `^`, `<<` and `<-` leave
/// no node for a query to name — nor `>` where it closes a type's
/// arguments — and stood plain beside a coloured `==`. Outside a comment
/// or a string each is an operator — but the `<` that opens a type's
/// arguments (`seq<int>`, `F<T>(x)`: right after a name, with no space on
/// either side) and the `>` that closes them, brackets.
fn dafny_mended(lines: Vec<HlLine>) -> Vec<HlLine> {
    let style_of = |name: &str| {
        HIGHLIGHT_NAMES
            .iter()
            .position(|n| *n == name)
            .and_then(|i| u8::try_from(i).ok())
    };
    let (Some(operator), Some(bracket)) = (style_of("operator"), style_of("punctuation.bracket"))
    else {
        return lines;
    };
    let word = |c: char| c == '_' || c == '?' || c == '\'' || c.is_alphanumeric();
    lines
        .into_iter()
        .map(|line| {
            let mut chars: Vec<(char, Option<u8>)> = line
                .spans
                .iter()
                .flat_map(|(text, style)| text.chars().map(move |c| (c, *style)))
                .collect();
            // How many type-argument lists are open.
            let mut open = 0usize;
            for i in 0..chars.len() {
                let (c, style) = chars[i];
                if style.is_some() || !matches!(c, '<' | '>' | '&' | '|' | '^' | '=' | '-') {
                    continue;
                }
                if c == '>' {
                    chars[i].1 = match open {
                        0 => Some(operator),
                        _ => {
                            open -= 1;
                            Some(bracket)
                        }
                    };
                    continue;
                }
                let before = i.checked_sub(1).map(|j| chars[j].0);
                let after = chars.get(i + 1).map(|ch| ch.0);
                let opens_arguments = c == '<'
                    && before.is_some_and(word)
                    && after.is_some_and(|a| word(a) || a == '(' || a == '[');
                // (`=` and `-` only as the rest of one of its signs:
                // `<=`, `<==>`, `<-`.)
                let part_of_sign = matches!(c, '=' | '-')
                    && before.is_some_and(|b| matches!(b, '<' | '='))
                    && i.checked_sub(1)
                        .is_some_and(|j| chars[j].1 == Some(operator));
                if opens_arguments {
                    open += 1;
                }
                chars[i].1 = match c {
                    '<' if opens_arguments => Some(bracket),
                    '=' | '-' if !part_of_sign => None,
                    _ => Some(operator),
                };
            }
            let mut spans: Vec<(String, Option<u8>)> = Vec::new();
            for (c, style) in chars {
                match spans.last_mut() {
                    Some((text, last)) if *last == style => text.push(c),
                    _ => spans.push((c.to_string(), style)),
                }
            }
            HlLine { spans }
        })
        .collect()
}

/// The highlighting of code another language's carries ([`Lang::injection_parts`]),
/// by the name the carrier gives it: a key or fence tag (`ts`, `scss`,
/// `javascript`), or a CSS-in-JS tag. `None` — the code left as the
/// carrier's text — for a language Clew does not highlight (`stylus`, `pug`).
fn injected<'a>(name: &str) -> Option<&'a HighlightConfiguration> {
    let lang = match name.to_ascii_lowercase().as_str() {
        "keyframes" | "createglobalstyle" | "injectglobal" | "styled" => Lang::Css,
        "svg" => Lang::Html,
        name => Lang::from_key(lang_for_fence(name)?)?,
    };
    // (Drawn by no query: [`shaded`].)
    if matches!(lang, Lang::Latex | Lang::Bibtex) {
        return None;
    }
    config_for(lang)
}

/// Where an Astro component's frontmatter ends: the byte after the line
/// that closes it, when the file opens with one (`---` on its first line,
/// blank lines aside, and again on a later one).
fn astro_frontmatter(source: &str) -> Option<(usize, usize, usize)> {
    let mut at = 0;
    let mut open = None;
    for line in source.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let bare = line.trim_end_matches(['\n', '\r']).trim_end();
        match open {
            None if bare.trim().is_empty() => continue,
            None if bare == "---" => open = Some(at),
            None => return None,
            Some(inner) if bare == "---" => return Some((inner, start, at)),
            Some(_) => {}
        }
    }
    None
}

/// An Astro component highlighted: its frontmatter (between the `---`
/// lines) as TypeScript, and its markup as HTML, with its scripts and
/// styles each in their own language.
fn highlight_astro(source: &str, config: &HighlightConfiguration) -> Vec<HlLine> {
    let Some((inner, close, end)) = astro_frontmatter(source) else {
        return highlight_with(source, config).unwrap_or_else(|| plain_lines(source));
    };
    let delimiter = HIGHLIGHT_NAMES
        .iter()
        .position(|n| *n == "punctuation.delimiter")
        .map(|i| i as u8);
    let fence = |text: &str| HlLine {
        spans: vec![(clean(text.trim_end_matches(['\n', '\r'])), delimiter)],
    };
    let head = &source[..inner];
    let mut lines: Vec<HlLine> = plain_lines(&head[..head.trim_end_matches(['\n', '\r']).len()]);
    if let Some(last) = lines.pop() {
        // The blank lines before the opening `---`, then the `---` itself.
        lines.push(HlLine {
            spans: last
                .spans
                .into_iter()
                .map(|(text, _)| (text, delimiter))
                .collect(),
        });
    }
    let front = &source[inner..close];
    match config_for(Lang::TypeScript) {
        Some(ts) => lines.extend(highlight_with(front, ts).unwrap_or_else(|| plain_lines(front))),
        None => lines.extend(plain_lines(front)),
    }
    lines.push(fence(&source[close..end]));
    let rest = &source[end..];
    lines.extend(highlight_with(rest, config).unwrap_or_else(|| plain_lines(rest)));
    lines
}

fn highlight_with(source: &str, config: &HighlightConfiguration) -> Option<Vec<HlLine>> {
    highlight_read_as(source, source, config)
}

/// `source` highlighted as `read` (the same length, byte for byte) is: its
/// styles read off `read`, its text `source`'s own.
fn highlight_read_as(
    source: &str,
    read: &str,
    config: &HighlightConfiguration,
) -> Option<Vec<HlLine>> {
    highlight_read_as_snapped(source, read, config, false)
}

/// [`highlight_read_as`], and with `snap` a style that starts or ends
/// inside one of `source`'s characters — `read` holding a narrower
/// stand-in there (Lean's `=> ` for `↦`) — moved to that character's
/// end: the character drawn in the style that starts at its first byte.
/// Without it, such a command was not highlighted at all.
fn highlight_read_as_snapped(
    source: &str,
    read: &str,
    config: &HighlightConfiguration,
    snap: bool,
) -> Option<Vec<HlLine>> {
    if read.len() != source.len() {
        return None;
    }
    let mut highlighter = Highlighter::new();
    let events = highlighter
        .highlight(config, read.as_bytes(), None, injected)
        .ok()?;

    let mut lines: Vec<HlLine> = Vec::new();
    let mut current = HlLine::default();
    let mut stack: Vec<u8> = Vec::new();
    for event in events {
        match event.ok()? {
            HighlightEvent::HighlightStart(h) => stack.push(h.0 as u8),
            HighlightEvent::HighlightEnd => {
                stack.pop();
            }
            HighlightEvent::Source { start, end } => {
                let style = stack.last().copied();
                let (start, end) = match snap {
                    true => (ceil_boundary(source, start), ceil_boundary(source, end)),
                    false => (start, end),
                };
                if start >= end {
                    continue;
                }
                let mut rest = source.get(start..end)?;
                while let Some(pos) = rest.find('\n') {
                    let (head, tail) = rest.split_at(pos);
                    if !head.is_empty() {
                        current.spans.push((clean(head), style));
                    }
                    lines.push(std::mem::take(&mut current));
                    rest = &tail[1..];
                }
                if !rest.is_empty() {
                    current.spans.push((clean(rest), style));
                }
            }
        }
    }
    if !current.spans.is_empty() {
        lines.push(current);
    }
    Some(lines)
}

/// The first character boundary of `text` at or after byte `at`.
fn ceil_boundary(text: &str, mut at: usize) -> usize {
    while at < text.len() && !text.is_char_boundary(at) {
        at += 1;
    }
    at.min(text.len())
}

/// Lean's reserved words: the keywords and command keywords no name can be
/// (`def at := 1` is an error), the tactics aside — `simp` and `exact` are
/// names, and stay as the grammar draws them.
const LEAN_RESERVED: &[&str] = &[
    "abbrev",
    "at",
    "attribute",
    "axiom",
    "break",
    "builtin_initialize",
    "by",
    "calc",
    "catch",
    "class",
    "coinductive",
    "continue",
    "declare_syntax_cat",
    "decreasing_by",
    "def",
    "deriving",
    "do",
    "elab",
    "elab_rules",
    "else",
    "end",
    "example",
    "export",
    "extends",
    "finally",
    "for",
    "forall",
    "from",
    "fun",
    "generalizing",
    "have",
    "hiding",
    "if",
    "import",
    "in",
    "include",
    "inductive",
    "infix",
    "infixl",
    "infixr",
    "initialize",
    "instance",
    "let",
    "local",
    "macro",
    "macro_rules",
    "match",
    "meta",
    "mut",
    "mutual",
    "namespace",
    "nofun",
    "nomatch",
    "noncomputable",
    "nonrec",
    "notation",
    "omit",
    "opaque",
    "open",
    "partial",
    "postfix",
    "prefix",
    "private",
    "protected",
    "public",
    "renaming",
    "return",
    "scoped",
    "section",
    "set_option",
    "show",
    "structure",
    "suffices",
    "syntax",
    "termination_by",
    "then",
    "theorem",
    "try",
    "universe",
    "unless",
    "unsafe",
    "using",
    "variable",
    "where",
    "while",
    "with",
];

/// Whether `c` is part of a Lean name as a reader sees one: letters and
/// digits (subscripts too), `_`, `'`, `!`, `?`, the dots between its parts
/// and the guillemets of a quoted one (`«show»`).
fn lean_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '\'' | '!' | '?' | '.' | '«' | '»')
}

/// Whether `c` is a Lean operator or notation character: the arrows and
/// the mathematical operators (`∈ ⊆ ≃ ∘ ∞ ⨅ ⋃`), `• × ¬`, the superscript
/// signs of `⁻¹`, and ASCII's arithmetic and comparison signs. Brackets
/// (`⟨ ⟩ ⦃ ⦄ ⟦ ⟧`) and letters are not; nor are `∀ ∃`, keywords.
fn lean_operator_char(c: char) -> bool {
    matches!(
        c,
        '+' | '-' | '*' | '/' | '%' | '=' | '<' | '>' | '^' | '&' | '$'
    ) || matches!(c, '•' | '×' | '¬' | '⁺' | '⁻' | '⁼')
        || (('\u{2190}'..='\u{22FF}').contains(&c) && !matches!(c, '∀' | '∃' | '∄'))
        || ('\u{2A00}'..='\u{2AFF}').contains(&c)
        || (('\u{27C0}'..='\u{27FF}').contains(&c) && !('\u{27E6}'..='\u{27EF}').contains(&c))
        || (('\u{2900}'..='\u{29FF}').contains(&c) && !('\u{2983}'..='\u{2998}').contains(&c))
}

/// A Lean command's highlighting mended where the grammar lost its place
/// (Lean's syntax is wider than its grammar: in Mathlib more than a third
/// of the commands hold something it cannot read). A reserved word
/// ([`LEAN_RESERVED`]) outside a comment or a string is a keyword, whatever
/// the grammar drew it as — `termination_by` was a variable, `mutual` a
/// built-in function, `show … from` a function and a variable; one inside
/// a longer name (`show_term`, `Foo.mutual`, `«show»`) is that name. And
/// an operator character it left plain (`∈`, `↑`, `⁻¹` in a term it could
/// not read) is drawn as the operators it knows are, the `¹` of `⁻¹` too.
fn lean_mended(lines: Vec<HlLine>) -> Vec<HlLine> {
    let Some(keyword) = HIGHLIGHT_NAMES.iter().position(|n| *n == "keyword") else {
        return lines;
    };
    let Some(operator) = HIGHLIGHT_NAMES.iter().position(|n| *n == "operator") else {
        return lines;
    };
    let (keyword, operator) = (keyword as u8, operator as u8);
    let literal = |style: Option<u8>| style.is_some_and(style_is_literal);
    lines
        .into_iter()
        .map(|line| {
            let mut chars: Vec<(char, Option<u8>)> = line
                .spans
                .iter()
                .flat_map(|(text, style)| text.chars().map(move |c| (c, *style)))
                .collect();
            let mut i = 0;
            while i < chars.len() {
                let (c, style) = chars[i];
                // The `¹` of `⁻¹`: a sign's, not a name's.
                if matches!(c, '¹' | '²' | '³') && i > 0 && matches!(chars[i - 1].0, '⁻' | '⁺')
                {
                    if style.is_none() || chars[i - 1].1 == Some(operator) {
                        chars[i].1 = chars[i - 1].1;
                    }
                    i += 1;
                    continue;
                }
                if lean_name_char(c) {
                    let end = (i..chars.len())
                        .find(|&j| !lean_name_char(chars[j].0))
                        .unwrap_or(chars.len());
                    let word: String = chars[i..end].iter().map(|(c, _)| *c).collect();
                    if !literal(style) && LEAN_RESERVED.contains(&word.as_str()) {
                        for ch in &mut chars[i..end] {
                            ch.1 = Some(keyword);
                        }
                    }
                    i = end;
                    continue;
                }
                if style.is_none() && lean_operator_char(c) {
                    chars[i].1 = Some(operator);
                }
                i += 1;
            }
            let mut spans: Vec<(String, Option<u8>)> = Vec::new();
            for (c, style) in chars {
                match spans.last_mut() {
                    Some((text, last)) if *last == style => text.push(c),
                    _ => spans.push((c.to_string(), style)),
                }
            }
            HlLine { spans }
        })
        .collect()
}

/// Whether style `idx` is a comment's (a doc comment's too).
pub fn style_is_comment(idx: u8) -> bool {
    HIGHLIGHT_NAMES
        .get(idx as usize)
        .is_some_and(|name| name.starts_with("comment"))
}

/// Whether a style index denotes a string, comment or escape scope — i.e. text
/// where brackets and identifiers should not be treated as code. Used by the
/// bracket matcher and occurrence highlighter to ignore literal text.
pub fn style_is_literal(idx: u8) -> bool {
    HIGHLIGHT_NAMES
        .get(idx as usize)
        .is_some_and(|name| LITERAL_STYLES.contains(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prints the tree of the Dafny file `DAFNY_DUMP` names, the ten-node
    /// chain around every expression folded away.
    #[test]
    #[ignore = "prints the tree of the file DAFNY_DUMP names"]
    fn dump_dafny_tree() {
        let Ok(path) = std::env::var("DAFNY_DUMP") else {
            return;
        };
        let text = std::fs::read_to_string(path).unwrap();
        let tree = parse(&text, Lang::Dafny).unwrap();
        fn show(node: tree_sitter::Node, field: Option<&str>, depth: usize, text: &str) {
            const CHAIN: &[&str] = &[
                "equiv_expression",
                "implies_explies_expression",
                "implies_expression",
                "logical_expression",
                "relational_expression",
                "shift_term",
                "term",
                "factor",
                "bitvector_factor",
                "as_expression",
                "unary_expression",
            ];
            if CHAIN.contains(&node.kind()) && node.child_count() == 1 {
                return show(node.child(0).unwrap(), field, depth, text);
            }
            if !node.is_named() {
                return;
            }
            let own = if node.named_child_count() == 0 {
                format!(" {:?}", &text[node.byte_range()])
            } else {
                String::new()
            };
            println!(
                "{}{}{}{}",
                "  ".repeat(depth),
                field.map(|f| format!("{f}: ")).unwrap_or_default(),
                node.kind(),
                own
            );
            let mut cursor = node.walk();
            for (i, child) in node.children(&mut cursor).enumerate() {
                show(child, node.field_name_for_child(i as u32), depth + 1, text);
            }
        }
        show(tree.root_node(), None, 0, &text);
    }

    /// Prints the tree of the Swift file `SWIFT_DUMP` names, each node
    /// with its field and, for a leaf, its text.
    #[test]
    #[ignore = "prints the tree of the file SWIFT_DUMP names"]
    fn dump_swift_tree() {
        let Ok(path) = std::env::var("SWIFT_DUMP") else {
            return;
        };
        let text = std::fs::read_to_string(path).unwrap();
        let tree = parse(&text, Lang::Swift).unwrap();
        fn show(node: tree_sitter::Node, field: Option<&str>, depth: usize, text: &str) {
            let own = if node.named_child_count() == 0 || !node.is_named() {
                format!(" {:?}", &text[node.byte_range()])
            } else {
                String::new()
            };
            let kind = match node.is_named() {
                true => node.kind().to_string(),
                false => format!("'{}'", node.kind()),
            };
            println!(
                "{}{}{}{} @{}",
                "  ".repeat(depth),
                field.map(|f| format!("{f}: ")).unwrap_or_default(),
                kind,
                own,
                node.start_position().row + 1
            );
            let mut cursor = node.walk();
            for (i, child) in node.children(&mut cursor).enumerate() {
                show(child, node.field_name_for_child(i as u32), depth + 1, text);
            }
        }
        show(tree.root_node(), None, 0, &text);
    }

    /// Reads every `.dfy` file under `DAFNY_SWEEP_DIR` and says what the
    /// grammar could not: the files with errors, how much of each is under
    /// one, and how long the slowest took.
    /// `DAFNY_SWEEP_DIR=<folder> cargo test -p clew-core --lib
    /// sweep_real_dafny -- --ignored --nocapture`
    #[test]
    #[ignore = "reads a folder of real Dafny named by DAFNY_SWEEP_DIR"]
    fn sweep_real_dafny() {
        let Ok(dir) = std::env::var("DAFNY_SWEEP_DIR") else {
            return;
        };
        let mut files = Vec::new();
        let mut stack = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "dfy") {
                    files.push(path);
                }
            }
        }
        files.sort();
        let (mut clean, mut bytes, mut bad_bytes) = (0, 0usize, 0usize);
        let mut slowest = (std::time::Duration::ZERO, String::new());
        for path in &files {
            let Ok(text) = std::fs::read_to_string(path) else {
                continue;
            };
            let started = std::time::Instant::now();
            let Some(tree) = parse(&text, Lang::Dafny) else {
                println!("UNPARSED {}", path.display());
                continue;
            };
            let took = started.elapsed();
            if took > slowest.0 {
                slowest = (took, path.display().to_string());
            }
            bytes += text.len();
            let mut errors: Vec<(usize, usize, String)> = Vec::new();
            let mut cursor = tree.walk();
            let mut stack = vec![tree.root_node()];
            while let Some(node) = stack.pop() {
                if node.is_error() || node.is_missing() {
                    let line = text[node.start_byte()..]
                        .lines()
                        .next()
                        .unwrap_or("")
                        .chars()
                        .take(90)
                        .collect();
                    errors.push((node.start_position().row + 1, node.byte_range().len(), line));
                    continue;
                }
                if node.has_error() {
                    stack.extend(node.children(&mut cursor));
                }
            }
            if errors.is_empty() {
                clean += 1;
                continue;
            }
            errors.sort();
            let under: usize = errors.iter().map(|e| e.1).sum();
            bad_bytes += under;
            println!(
                "{} — {} errors, {} of {} bytes",
                path.display(),
                errors.len(),
                under,
                text.len()
            );
            for (line, len, text) in errors.iter().take(4) {
                println!("    {line}: [{len}] {text}");
            }
        }
        println!(
            "{clean} of {} files read whole; {bad_bytes} of {bytes} bytes under an error; slowest {:?} {}",
            files.len(),
            slowest.0,
            slowest.1
        );
    }

    /// A sweep of real Swift: every `.swift` file under SWIFT_SWEEP_DIR,
    /// parsed, its errors and missing nodes counted and the first of them
    /// shown, and read as Clew reads it (outline, docs, calls, tests, `#if`
    /// lines), so that nothing panics on real code.
    /// `SWIFT_SWEEP_DIR=<folder> cargo test -p clew-core --lib
    /// sweep_real_swift -- --ignored --nocapture`
    #[test]
    #[ignore = "reads a folder of real Swift named by SWIFT_SWEEP_DIR"]
    fn sweep_real_swift() {
        let Ok(dir) = std::env::var("SWIFT_SWEEP_DIR") else {
            return;
        };
        let mut files = Vec::new();
        let mut stack = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "swift") {
                    files.push(path);
                }
            }
        }
        files.sort();
        let (mut clean, mut bytes, mut bad_bytes, mut symbols) = (0, 0usize, 0usize, 0usize);
        let mut slowest = (std::time::Duration::ZERO, String::new());
        for path in &files {
            let Ok(text) = std::fs::read_to_string(path) else {
                continue;
            };
            let started = std::time::Instant::now();
            let Some(tree) = parse(&text, Lang::Swift) else {
                println!("UNPARSED {}", path.display());
                continue;
            };
            let took = started.elapsed();
            if took > slowest.0 {
                slowest = (took, path.display().to_string());
            }
            bytes += text.len();
            let outline = crate::outline::extract(&text, "swift");
            symbols += outline.len();
            let _ = crate::docs::extract(&text, "swift", &outline);
            let located = crate::outline::located_in(&tree, &text, Lang::Swift);
            let _ = crate::swift::calls(tree.root_node(), &text, &located);
            let _ = crate::swift::context(&text, &located);
            let _ = crate::langtests::tests("swift", &path.to_string_lossy(), &text);
            let _ = crate::swift::inactive_lines(&text, "macos", "aarch64");
            let mut errors: Vec<(usize, usize, String)> = Vec::new();
            let mut cursor = tree.walk();
            let mut stack = vec![tree.root_node()];
            while let Some(node) = stack.pop() {
                if node.is_error() || node.is_missing() {
                    let line = text[node.start_byte()..]
                        .lines()
                        .next()
                        .unwrap_or("")
                        .chars()
                        .take(90)
                        .collect();
                    errors.push((node.start_position().row + 1, node.byte_range().len(), line));
                    continue;
                }
                if node.has_error() {
                    stack.extend(node.children(&mut cursor));
                }
            }
            if errors.is_empty() {
                clean += 1;
                continue;
            }
            errors.sort();
            let under: usize = errors.iter().map(|e| e.1).sum();
            bad_bytes += under;
            println!(
                "{} — {} errors, {} of {} bytes",
                path.display(),
                errors.len(),
                under,
                text.len()
            );
            for (line, len, text) in errors.iter().take(4) {
                println!("    {line}: [{len}] {text}");
            }
        }
        println!(
            "{clean} of {} files read whole; {bad_bytes} of {bytes} bytes under an error; {symbols} symbols; slowest {:?} {}",
            files.len(),
            slowest.0,
            slowest.1
        );
    }

    /// Python's `type` statement (PEP 695) opens with a keyword, as `class`
    /// does; a variable called `type` stays a name.
    #[test]
    fn pythons_type_statement_opens_with_a_keyword() {
        let src = "type Vector = list[float]\ntype = 3\nclass A: pass\n";
        let lines = highlight_lines(src, Some("python"));
        let class = |line: usize, text: &str| {
            lines[line]
                .spans
                .iter()
                .find(|(t, _)| t == text)
                .and_then(|(_, c)| c.map(|c| HIGHLIGHT_NAMES[c as usize]))
        };
        assert_eq!(class(0, "type"), Some("keyword"));
        assert_eq!(class(2, "class"), Some("keyword"));
        assert_ne!(class(1, "type"), Some("keyword"));
    }

    /// Rust's all-caps names are constants (`const MAX`, `Self::ORIGIN`),
    /// not variants; a loop label's name is a label as a lifetime's is.
    #[test]
    fn rust_constants_and_loop_labels_have_their_own_colours() {
        let src = "pub const MAX: u32 = 10;\nfn f() -> u32 {\n    \
                   'outer: loop { break 'outer; }\n    Self::ORIGIN + MAX + Some(1).unwrap()\n}\n";
        let lines = highlight_lines(src, Some("rust"));
        let class = |line: usize, text: &str| {
            lines[line]
                .spans
                .iter()
                .find(|(t, _)| t == text)
                .and_then(|(_, c)| c.map(|c| HIGHLIGHT_NAMES[c as usize]))
        };
        assert_eq!(class(0, "MAX"), Some("constant"));
        assert_eq!(class(3, "ORIGIN"), Some("constant"));
        assert_eq!(class(3, "MAX"), Some("constant"));
        assert_eq!(class(3, "Some"), Some("function"));
        assert_eq!(class(2, "outer"), Some("label"));
    }

    /// A Dart call through a null assertion (`handler!(request)`) is read
    /// as a call, not an error; a negation (`!(a && b)`, `a != (b)`) is
    /// left as it is.
    #[test]
    fn a_dart_call_through_a_null_assertion_is_read_whole() {
        let src = "Future<Response> f(Request r) {\n  return Future.sync(() => handler!(r)).then((x) => _h!(x));\n}\n";
        assert!(!parse(src, Lang::Dart).unwrap().root_node().has_error());
        assert_eq!(dart_readable(src).map(|r| r.len()), Some(src.len()));
        assert_eq!(
            dart_readable("bool g(a, b) => !(a && b) || a != (b);\n"),
            None
        );
    }

    /// A C function's specifier macros are read past as C++'s are
    /// (jemalloc's `JEMALLOC_ALWAYS_INLINE void`, Lua's `LUA_API int
    /// (lua_gettop) (…)`), but an all-capitals type the function's name
    /// follows at once (flex's `YY_BUFFER_STATE yy_scan_string(…)`) is its
    /// type, kept.
    #[test]
    fn a_c_function_after_its_specifier_macros_is_read_whole() {
        for src in [
            "JEMALLOC_ALWAYS_INLINE void\narena_dalloc(int *p) {\n    free(p);\n}\n",
            "LUA_API int (lua_gettop) (lua_State *L) {\n  return 0;\n}\n",
            "JEMALLOC_ALWAYS_INLINE bool\nsz_large(size_t n) {\n    return n > 4;\n}\n",
        ] {
            let readable = without_export_macros(src, true).expect(src);
            assert_eq!(readable.len(), src.len());
            assert!(
                !parse(src, Lang::C).unwrap().root_node().has_error(),
                "{src}"
            );
        }
        // A macro between `if` and its condition (fmt's `if
        // FMT_CONSTEXPR20 (…)`), in C++.
        let cpp = "template <typename T> void push_back(const T& arg) {\n  if FMT_CONSTEXPR20 (need_copy<T>::value)\n    emplace(arg);\n  else\n    emplace(arg);\n}\n";
        assert!(without_export_macros(cpp, false).is_some());
        assert!(
            !parse(cpp, Lang::Cpp).unwrap().root_node().has_error(),
            "{cpp}"
        );
        let flex = "YY_BUFFER_STATE yy_scan_string ( const char *yy_str );\n";
        assert_eq!(without_export_macros(flex, true), None);
        assert!(!parse(flex, Lang::C).unwrap().root_node().has_error());
    }

    /// C the grammar cannot read for its preprocessor's groups is read as
    /// the preprocessor leaves one way of it: a block a group opens and
    /// another closes (decNumber's `#if DECSUBSET` / `if (set->extended) {`
    /// / `#endif` … `#if DECSUBSET` / `}` / `#endif`), a branch of a call's
    /// head (`lua_pushnumber(L,`), K&R and ANSI parameter lists, a
    /// statement's heads, a C file's `extern "C"`, a `#define` in a body —
    /// every line where it was, a group that reads whole left as written.
    #[test]
    fn a_c_function_across_preprocessor_groups_is_read_whole() {
        let src = "#ifdef __cplusplus\nextern \"C\"\n#endif\nvoid *alloca (size_t);\n#ifdef HAVE_X\n#include <x.h>\n#endif\nint power(int set, int n) {\n  int r = 0;\n#if DECSUBSET\n  if (set) {\n#endif\n    r = invert(n);\n#if DECSUBSET\n  }\n#endif\n#if LUA_VERSION_NUM < 503\n  push_number(n,\n#else\n  push_integer(n,\n#endif\n    r);\n#ifdef _WIN32\n  if (local_s(r))\n#else\n  if (local_r(r) == 0)\n#endif\n    r = 1;\n#define GET(v) do { \\\n    v = next(); \\\n  } while (0)\n  GET(r);\n  return r;\n}\ndouble\nstrtod\n#ifdef KR_headers\n  (s00, se) char *s00; char **se;\n#else\n  (const char *s00, char **se)\n#endif\n{\n  return parse(s00);\n}\n#if 0\nvoid dead() {\n#else\nvoid live() {\n#endif\n  work();\n}\n";
        let readable = without_export_macros(src, true).expect(src);
        assert_eq!(readable.len(), src.len());
        assert_eq!(readable.lines().count(), src.lines().count());
        assert!(readable.contains("#include <x.h>"), "{readable}");
        assert!(!readable.contains("extern"), "{readable}");
        assert!(
            !readable.contains("KR_headers") && readable.contains("(const char *s00"),
            "{readable}"
        );
        assert!(
            readable.contains("void live()") && !readable.contains("void dead()"),
            "{readable}"
        );
        let tree = parse(src, Lang::C).unwrap();
        assert!(!tree.root_node().has_error(), "{readable}");
        let names: Vec<String> = crate::outline::located_in(&tree, src, Lang::C)
            .into_iter()
            .map(|l| l.symbol.name)
            .collect();
        for name in ["power", "strtod", "live"] {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
        }
    }

    /// Audit 22's: an annotation macro after a C++ function's parameter
    /// list — gtest's `GTEST_LOCK_EXCLUDED_(mutex_)` on the next line,
    /// Abseil's `ABSL_LOCKS_EXCLUDED(mu_)`, `SPDLOG_NOEXCEPT` — is no part of
    /// its name, in a definition or a class's declaration; a macro called in
    /// a control statement's body (`if (lvl) LOG_IT(lvl);`) is kept.
    #[test]
    fn a_cpp_function_before_its_annotation_macro_is_read_whole() {
        let src = "void flush_() SPDLOG_NOEXCEPT {\n  go();\n}\nvoid Plain() ABSL_LOCKS_EXCLUDED(mu_) {\n  go();\n}\nvoid Two(int a)\n    GTEST_LOCK_EXCLUDED_(mutex_) {\n  go();\n}\nclass Logger {\n public:\n  void flush() SPDLOG_NOEXCEPT;\n  void log(int lvl) const GTEST_LOCK_EXCLUDED_(mu_);\n  virtual void sink() GTEST_MUST_USE_RESULT_ = 0;\n};\nvoid Logger::log(int lvl) const GTEST_LOCK_EXCLUDED_(mu_) {\n  if (lvl) LOG_IT(lvl);\n}\nvoid Wide(int a) ABSL_LOCKS_EXCLUDED(mu_,\n    other_) {\n  go();\n}\n";
        let readable = without_export_macros(src, false).expect(src);
        assert_eq!(readable.len(), src.len());
        // (Every line where it was.)
        assert_eq!(readable.lines().count(), src.lines().count(), "{readable}");
        // A macro's calls, one after another with no `;`, are kept.
        let conf = "void conf() {\n  CONF_HANDLE_BOOL(opt_abort, \"abort\")\n  CONF_HANDLE_SIZE_T(opt_x,\n      \"x\", 1)\n  CONF_HANDLE_BOOL(opt_y, \"y\");\n}\n";
        assert_eq!(annotation_macros(conf), []);
        assert!(readable.contains("LOG_IT(lvl)"), "{readable}");
        assert!(
            !readable.contains("ABSL_")
                && !readable.contains("GTEST_")
                && !readable.contains("SPDLOG_"),
            "{readable}"
        );
        let tree = parse(src, Lang::Cpp).unwrap();
        assert!(!tree.root_node().has_error(), "{readable}");
        let names: Vec<String> = crate::outline::located_in(&tree, src, Lang::Cpp)
            .into_iter()
            .map(|l| l.symbol.name)
            .collect();
        for name in [
            "flush_", "Plain", "Two", "Logger", "flush", "log", "sink", "Wide",
        ] {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
        }
        assert!(
            names.iter().all(|n| !n.ends_with('_') || n == "flush_"),
            "{names:?}"
        );
    }

    /// Kotlin the grammar reads as an error that swallows the rest of a
    /// class — `where` and `get` and `dynamic` as names, `suspend { … }`, a
    /// `when` guard, a multi-dollar string, context parameters, an
    /// annotated getter — is read whole: the rewrite keeps every byte's
    /// place, and the tree has no error. Code it needs no rewrite for is
    /// left alone, a constraint's `where` and a getter's `get()` among it.
    #[test]
    fn kotlin_the_grammar_misreads_is_read_whole() {
        let cases = [
            "class Query(where: Op?) {\n    fun where(p: Op): Query {\n        where?.let { error(\"x\") }\n        where = p\n        return this\n    }\n}\n",
            "fun t() {\n    val id = Cities.insert { it[name] = \"x\" } get Cities.id\n}\n",
            "fun f() {\n    val d = Format(\"x\")\n    get(\"/{id}\") {\n        val i = call.id ?: return@get\n    }\n    route {\n        get {\n            call.ok()\n        }\n    }\n}\n",
            "fun f(x: Any) = when (x) {\n    is Column<*> if x.isId() -> 1\n    is Join if (\n        a && b\n    ) -> 2\n    else -> 3\n}\n",
            "val m = mapOf(Get to suspend { client.get(\"/\") })\n",
            "@Value($$\"${spring.show-sql:false}\")\nval json = $$\"{\\\"$foo\\\": 1}\"\n",
            "class P {\n    context(_: Scope)\n    fun a() {}\n    fun b(block: context(Scope) P.() -> Unit) {\n        context(Scope()) { block() }\n    }\n}\n",
            "fun Route.all() {\n    dynamic()\n}\nfun Route.dynamic() {}\n",
            "class S {\n    val identifier\n        @OptIn(Api::class)\n        get() = 1\n}\n",
            "public abstract class Reader {\n  public class Options\n  private constructor(\n    internal val strings: Array<out String>,\n  ) {\n    public fun strings(): List<String> = listOf()\n  }\n  public fun peek(): Int = 0\n}\n",
        ];
        for src in cases {
            assert!(parse(src, Lang::Kotlin).is_some());
            let readable = kotlin_readable(src).expect(src);
            assert_eq!(readable.len(), src.len(), "{src}");
            assert_eq!(
                readable.matches('\n').count(),
                src.matches('\n').count(),
                "{src}"
            );
            let tree = parse(src, Lang::Kotlin).unwrap();
            assert!(!tree.root_node().has_error(), "{src}\n{readable}");
        }
        for src in [
            "fun <T> max(a: T): T where T : Comparable<T> = a\n",
            "class C {\n    val n: Int\n        get() = 1\n}\n",
            "suspend fun f() {}\n",
            "val s = \"cost $$\" + \"${x}\"\n",
        ] {
            assert_eq!(kotlin_readable(src), None, "{src}");
        }
        // The class and its members, by their own names.
        let src = cases[0];
        let names: Vec<String> = crate::outline::extract(src, "kotlin")
            .into_iter()
            .map(|s| format!("{} {}", s.kind, s.name))
            .collect();
        assert!(names.contains(&"class Query".to_string()), "{names:?}");
        assert!(
            names.contains(&"method where".to_string())
                || names.contains(&"function where".to_string()),
            "{names:?}"
        );
        // Drawn as written.
        let drawn: String = highlight_lines(src, Some("kotlin"))
            .into_iter()
            .flat_map(|l| l.spans.into_iter().map(|(t, _)| t))
            .collect::<Vec<_>>()
            .join("");
        assert!(drawn.contains("where = p"), "{drawn}");
    }

    /// What a Rust span is called, by its text, on the line it is on.
    fn rust_kinds(src: &str) -> Vec<Vec<(String, &'static str)>> {
        highlight_lines(src, Some("rust"))
            .into_iter()
            .map(|l| {
                l.spans
                    .into_iter()
                    .filter(|(t, _)| !t.trim().is_empty())
                    .map(|(t, s)| (t, s.map_or("-", |i| HIGHLIGHT_NAMES[i as usize])))
                    .collect()
            })
            .collect()
    }

    /// Rust's spans tell apart what Clew's palette colours apart: a function
    /// where it is defined from one called, the module path before a name,
    /// a macro, and an attribute as one whole, brackets and all.
    #[test]
    fn rust_spans_tell_apart_what_the_palette_does() {
        let lines = rust_kinds(
            "#[cfg(not(windows))]\n\
             pub fn rel_string(rel: &std::path::Path) -> String {\n\
             \x20   if cfg!(windows) { std::env::var_os(v) } else { PathBuf::from(x) }\n\
             \x20   tokio::select! { _ = a => {} }\n\
             }\n",
        );
        let kind = |line: usize, text: &str| {
            lines[line]
                .iter()
                .filter(|(t, _)| t.trim() == text)
                .map(|(_, k)| *k)
                .collect::<Vec<_>>()
        };
        assert!(
            lines[0].iter().all(|(_, k)| *k == "attribute"),
            "{:?}",
            lines[0]
        );
        assert_eq!(kind(1, "rel_string"), ["function.definition"]);
        assert_eq!(kind(1, "std"), ["module"]);
        assert_eq!(kind(1, "path"), ["module"]);
        assert_eq!(kind(1, "::"), ["module", "module"]);
        assert_eq!(kind(1, "Path"), ["type"]);
        assert_eq!(kind(2, "cfg"), ["function.macro"]);
        assert_eq!(kind(2, "!"), ["function.macro"]);
        assert_eq!(kind(2, "var_os"), ["function"]);
        // A macro named by its path is a macro too.
        assert_eq!(kind(3, "select"), ["function.macro"]);
        assert_eq!(kind(3, "tokio"), ["module"]);
        // A type's `::` is not a module's.
        assert_eq!(kind(2, "::"), ["module", "module", "punctuation.delimiter"]);
    }

    const RUST_SRC: &str = "/// Doc comment.\npub fn add(a: i32, b: i32) -> i32 {\n\tlet s = \"x\\n\";\n    a + b\n}\n\nstruct Point {\n    x: f64,\n}\n";

    #[test]
    fn highlighted_line_count_matches_plain() {
        let plain = plain_lines(RUST_SRC);
        let highlighted = highlight_lines(RUST_SRC, Some("rust"));
        assert_eq!(plain.len(), highlighted.len());
        assert_eq!(plain.len(), RUST_SRC.lines().count());
    }

    #[test]
    fn highlighting_produces_styled_spans() {
        let lines = highlight_lines(RUST_SRC, Some("rust"));
        let styled = lines
            .iter()
            .flat_map(|l| &l.spans)
            .filter(|(_, style)| style.is_some())
            .count();
        assert!(styled > 3, "expected styled spans, got {styled}");
    }

    #[test]
    fn line_text_is_preserved() {
        let lines = highlight_lines(RUST_SRC, Some("rust"));
        let reassembled: String = lines[3].spans.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(reassembled, "    a + b");
    }

    #[test]
    fn tabs_and_crlf_are_cleaned() {
        let lines = plain_lines("a\tb\r\nc\r\n");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].spans[0].0, "a    b");
        assert_eq!(lines[1].spans[0].0, "c");
    }

    /// What would end a code line where it stands, or reorder it, is drawn
    /// as U+FFFD, one for one: plain or highlighted, the line keeps its
    /// columns and shows everything it holds, in order.
    #[test]
    fn breaks_and_direction_controls_are_drawn_as_replacements() {
        let src = "let ok = check();\u{2029}evil(); // \u{202E}dlrow\u{2066}x\u{2069}\u{1C}\u{85}";
        let shown =
            "let ok = check();\u{FFFD}evil(); // \u{FFFD}dlrow\u{FFFD}x\u{FFFD}\u{FFFD}\u{FFFD}";
        for lines in [plain_lines(src), highlight_lines(src, Some("rust"))] {
            assert_eq!(lines.len(), 1);
            let text: String = lines[0].spans.iter().map(|(t, _)| t.as_str()).collect();
            assert_eq!(text, shown);
            assert_eq!(text.chars().count(), src.chars().count());
        }
        // Text that only reads right to left is left alone.
        assert_eq!(plain_lines("s = \"שלום\"")[0].spans[0].0, "s = \"שלום\"");
        // Names and previews shown outside the code view, the same way.
        assert_eq!(in_order("evil\u{202E}txt.exe"), "evil\u{FFFD}txt.exe");
        assert!(matches!(
            in_order("plain.rs"),
            std::borrow::Cow::Borrowed(_)
        ));
        // A name holding a line break is one name.
        assert_eq!(in_order("a.rs\nb.rs\r"), "a.rs\u{FFFD}b.rs\u{FFFD}");
        // A line drops its `\r`, as the code view does: the end of a CRLF
        // line is no character, and one inside does not split it.
        assert_eq!(line_in_order("a\rb\u{202E}c\r"), "ab\u{FFFD}c");
        assert!(matches!(
            line_in_order("plain"),
            std::borrow::Cow::Borrowed(_)
        ));
    }

    #[test]
    fn unknown_language_falls_back_to_plain() {
        let lines = highlight_lines("hello\nworld", None);
        assert_eq!(lines.len(), 2);
        assert!(
            lines
                .iter()
                .all(|l| l.spans.iter().all(|(_, s)| s.is_none()))
        );
    }

    #[test]
    fn detect_by_extension() {
        assert_eq!(detect(Path::new("a/b.rs")), Some("rust"));
        assert_eq!(detect(Path::new("x.tsx")), Some("tsx"));
        assert_eq!(detect(Path::new("x.zig")), Some("zig"));
        assert_eq!(detect(Path::new("x.H")), Some("c"));
        assert_eq!(detect(Path::new("x.unknown")), None);
    }

    #[test]
    fn zig_highlights() {
        let src = "const std = @import(\"std\");\npub fn main() void {}\n";
        let lines = highlight_lines(src, Some("zig"));
        assert_eq!(lines.len(), 2);
        let styled = lines
            .iter()
            .flat_map(|l| &l.spans)
            .filter(|(_, s)| s.is_some())
            .count();
        assert!(styled > 2, "expected Zig highlighting, got {styled}");
        assert_eq!(lang_name("zig"), Some("Zig"));
    }

    /// The style of the span holding `needle` (every span is searched, so the
    /// needle must be unique to the construct under test).
    fn style_of(lines: &[HlLine], needle: &str) -> Option<Option<u8>> {
        lines
            .iter()
            .flat_map(|l| &l.spans)
            .find(|(t, _)| t.contains(needle))
            .map(|(_, s)| *s)
    }

    /// The languages with grammars of their own are highlighted through and
    /// through: their keywords, functions, types, comments and strings each
    /// take a style of clew's.
    #[test]
    fn the_newer_languages_are_highlighted_through_and_through() {
        for (lang, source) in [
            ("php", include_str!("../tests/fixtures/langs/a.php")),
            ("ruby", include_str!("../tests/fixtures/langs/a.rb")),
            ("csharp", include_str!("../tests/fixtures/langs/a.cs")),
            ("erlang", include_str!("../tests/fixtures/langs/a.erl")),
            ("haskell", include_str!("../tests/fixtures/langs/a.hs")),
            ("zig", include_str!("../tests/fixtures/langs/a.zig")),
            ("blood", include_str!("../tests/fixtures/langs/a.blood")),
        ] {
            let lines = highlight_lines(source, static_key(lang));
            let styles: std::collections::BTreeSet<&str> = lines
                .iter()
                .flat_map(|l| &l.spans)
                .filter_map(|(_, s)| *s)
                .map(|s| {
                    HIGHLIGHT_NAMES[s as usize]
                        .split('.')
                        .next()
                        .unwrap_or_default()
                })
                .collect();
            for wanted in ["keyword", "comment", "string", "function"] {
                assert!(styles.contains(wanted), "{lang}: no {wanted} in {styles:?}");
            }
            assert!(
                styles.contains("type") || styles.contains("constructor"),
                "{lang}: no type in {styles:?}"
            );
        }
    }

    /// Every language that has strings and comments must style BOTH as
    /// literal text — and the bracket inside each must read as literal, which
    /// is what the bracket matcher and occurrence highlighter ask. TypeScript,
    /// TSX and C++ used to fail this outright: their grammar crates ship only
    /// a delta over JavaScript / C, and that delta was used alone.
    #[test]
    fn strings_and_comments_are_literal_in_every_language() {
        // (key, source, string needle, comment needle)
        let cases: &[(&str, &str, Option<&str>, Option<&str>)] = &[
            (
                "rust",
                "fn f() { let s = \"s{\"; } // c{\n",
                Some("s{"),
                Some("// c{"),
            ),
            ("python", "s = \"s{\"  # c{\n", Some("s{"), Some("# c{")),
            (
                "javascript",
                "const s = \"s{\"; // c{\n",
                Some("s{"),
                Some("// c{"),
            ),
            (
                "typescript",
                "const s: string = \"s{\"; // c{\n",
                Some("s{"),
                Some("// c{"),
            ),
            (
                "tsx",
                "const s = \"s{\"; // c{\nconst e = <div/>;\n",
                Some("s{"),
                Some("// c{"),
            ),
            (
                "go",
                "package p\nvar s = \"s{\" // c{\n",
                Some("s{"),
                Some("// c{"),
            ),
            ("dart", "var s = 's{'; // c{\n", Some("s{"), Some("// c{")),
            (
                "c",
                "char *s = \"s{\"; /* c{ */\nchar b = '{';\n",
                Some("s{"),
                Some("/* c{ */"),
            ),
            (
                "cpp",
                "auto s = \"s{\"; // c{\nchar b = '{';\n",
                Some("s{"),
                Some("// c{"),
            ),
            (
                "java",
                "class A { String s = \"s{\"; // c{\n}\n",
                Some("s{"),
                Some("// c{"),
            ),
            ("json", "{\"k\": \"s{\"}\n", Some("s{"), None),
            ("bash", "s=\"s{\" # c{\n", Some("s{"), Some("# c{")),
            ("yaml", "k: \"s{\" # c{\n", Some("s{"), Some("# c{")),
            ("toml", "k = \"s{\" # c{\n", Some("s{"), Some("# c{")),
            (
                "html",
                "<p title=\"s{\"></p><!-- c{ -->\n",
                Some("s{"),
                Some("<!-- c{ -->"),
            ),
            (
                "css",
                "a { content: \"s{\"; } /* c{ */\n",
                Some("s{"),
                Some("/* c{ */"),
            ),
            (
                "zig",
                "const s = \"s{\"; // c{\n",
                Some("s{"),
                Some("// c{"),
            ),
            ("sql", "SELECT 's{'; -- c{\n", Some("s{"), Some("-- c{")),
            // tree-sitter-lean 0.3.0 reads every `{` in a string as an
            // interpolation, `s!` or not, so `"s{"` does not parse; a `(` in
            // one is the bracket this checks.
            ("lean", "def s := \"s(\" -- c(\n", Some("s("), Some("-- c(")),
            (
                "php",
                "<?php $s = \"s{\"; // c{\n",
                Some("s{"),
                Some("// c{"),
            ),
            ("ruby", "s = \"s{\" # c{\n", Some("s{"), Some("# c{")),
            (
                "csharp",
                "class A { string s = \"s{\"; // c{\n}\n",
                Some("s{"),
                Some("// c{"),
            ),
            ("erlang", "s() -> \"s{\". % c{\n", Some("s{"), Some("% c{")),
            ("haskell", "s = \"s{\" -- c{\n", Some("s{"), Some("-- c{")),
            (
                "vue",
                "<template><p title=\"s{\">{{ 'i{' }}</p><!-- c{ --></template>\n<script>const t = \"j{\" // d{\n</script>\n",
                Some("s{"),
                Some("<!-- c{ -->"),
            ),
            // A `{` in a Svelte attribute's value opens an expression
            // (`title="a {b}"`), so a `(` is the bracket this checks there.
            (
                "svelte",
                "<p title=\"s(\">{'i{'}</p><!-- c{ -->\n<script>const t = \"j{\" // d{\n</script>\n",
                Some("s("),
                Some("<!-- c{ -->"),
            ),
            (
                "astro",
                "---\nconst t = \"j{\" // d{\n---\n<p title=\"s{\"></p><!-- c{ -->\n",
                Some("s{"),
                Some("<!-- c{ -->"),
            ),
            (
                "scss",
                "a { content: \"s{\"; } // c{\n",
                Some("s{"),
                Some("// c{"),
            ),
            (
                "less",
                "a { content: \"s{\"; } // c{\n",
                Some("s{"),
                Some("// c{"),
            ),
            (
                "kotlin",
                "val s = \"s{\" // c{\n",
                Some("s{"),
                Some("// c{"),
            ),
            ("scala", "val s = \"s{\" // c{\n", Some("s{"), Some("// c{")),
            ("elixir", "s = \"s{\" # c{\n", Some("s{"), Some("# c{")),
            (
                "dafny",
                "const s := \"s{\" // c{\n",
                Some("s{"),
                Some("// c{"),
            ),
            (
                "solidity",
                "string constant S = \"s{\"; // c{\n",
                Some("s{"),
                Some("// c{"),
            ),
            ("lua", "local s = \"s{\" -- c{\n", Some("s{"), Some("-- c{")),
            ("swift", "let s = \"s{\" // c{\n", Some("s{"), Some("// c{")),
            ("latex", "\\verb|s{| % c{\n", Some("s{"), Some("% c{")),
            // What stands between a bibliography's works is its comment.
            (
                "bibtex",
                "by hand c{\n@misc{a, note = \"s(\"}\n",
                Some("s("),
                Some("c{"),
            ),
            (
                "typst",
                "#let s = \"s{\" // c{\n",
                Some("s{"),
                Some("// c{"),
            ),
            (
                "blood",
                "const S: str = \"s{\" // c{\n",
                Some("s{"),
                Some("// c{"),
            ),
            (
                "rattle",
                "const S: &str = \"s{\"; // c{\n",
                Some("s{"),
                Some("// c{"),
            ),
            (
                "antt",
                "s : String\ns = \"s{\" -- c{\n",
                Some("s{"),
                Some("-- c{"),
            ),
        ];
        assert_eq!(cases.len(), Lang::ALL.len(), "a language is missing here");
        for (key, src, string, comment) in cases {
            let lines = highlight_lines(src, static_key(key));
            for needle in [string, comment].into_iter().flatten() {
                let style = style_of(&lines, needle)
                    .unwrap_or_else(|| panic!("{key}: no span holds {needle:?} in {lines:?}"));
                assert!(
                    style.is_some_and(style_is_literal),
                    "{key}: {needle:?} is not literal (style {style:?}) in {lines:?}"
                );
            }
        }
        // C/C++ character literals are text too: the C query calls them numbers.
        for key in ["c", "cpp"] {
            let lines = highlight_lines("char b = '{';\n", static_key(key));
            let style = style_of(&lines, "'{'").flatten();
            assert!(style.is_some_and(style_is_literal), "{key}: {lines:?}");
        }
    }

    /// The composed queries keep each dialect's own captures: TypeScript
    /// keywords the JavaScript query does not know, and C++ keywords the C
    /// query does not know.
    #[test]
    fn dialect_queries_still_apply_on_top_of_their_base() {
        let keyword = HIGHLIGHT_NAMES
            .iter()
            .position(|n| *n == "keyword")
            .unwrap() as u8;
        let ts = highlight_lines(
            "interface A { x: number }\nconst y = 1;\n",
            Some("typescript"),
        );
        assert_eq!(style_of(&ts, "interface"), Some(Some(keyword)), "{ts:?}");
        assert_eq!(style_of(&ts, "const"), Some(Some(keyword)), "{ts:?}");
        let cpp = highlight_lines(
            "namespace n { class A {}; }\nint main() { return 0; }\n",
            Some("cpp"),
        );
        assert_eq!(style_of(&cpp, "namespace"), Some(Some(keyword)), "{cpp:?}");
        assert_eq!(style_of(&cpp, "return"), Some(Some(keyword)), "{cpp:?}");
    }

    /// Every shipped query compiles against its grammar, so none of them can
    /// fail silently at run time (which read as "this file has no symbols" or
    /// as uncolored text).
    #[test]
    fn every_shipped_query_compiles() {
        for &lang in Lang::ALL {
            assert_eq!(highlight_error(lang.key()), None, "{lang:?} highlights");
            match tags_query(lang) {
                Ok(_) => assert!(!lang.tags_parts().is_empty()),
                Err(QueryError::Unsupported) => assert!(lang.tags_parts().is_empty()),
                Err(e) => panic!("{lang:?} tags: {e}"),
            }
        }
    }

    /// The table is the single source of truth: keys round-trip, no extension
    /// or fence alias is claimed by two languages, and the enum order is the
    /// `ALL` order the per-language caches index by.
    #[test]
    fn the_language_table_is_consistent() {
        for (i, &lang) in Lang::ALL.iter().enumerate() {
            assert_eq!(lang as usize, i);
            assert_eq!(Lang::from_key(lang.key()), Some(lang));
            assert_eq!(static_key(lang.key()), Some(lang.key()));
            assert_eq!(lang_for_fence(lang.key()), Some(lang.key()));
            assert!(!lang.extensions().is_empty(), "{lang:?} has no extension");
            for ext in lang.extensions() {
                assert_eq!(
                    detect(Path::new(&format!("f.{ext}"))),
                    Some(lang.key()),
                    "extension {ext} is claimed twice"
                );
            }
            for alias in lang.fence_aliases() {
                assert_eq!(lang_for_fence(alias), Some(lang.key()), "alias {alias}");
            }
        }
        assert_eq!(lang_for_fence(" C++ "), Some("cpp"));
        assert_eq!(lang_for_fence("console"), Some("bash"));
        assert_eq!(lang_for_fence("brainfuck"), None);
        assert_eq!(static_key("klingon"), None);
    }

    /// The key a file at `path` holding `content` is parsed as.
    fn parsed_as(path: &str, content: &str) -> Option<&'static str> {
        Lang::for_source(detect(Path::new(path))?, content).map(Lang::key)
    }

    /// `.h` is shared by C and C++; the content decides. Only syntax that is
    /// invalid C counts, so a C header — `extern "C"` guard and all — stays C.
    #[test]
    fn a_cpp_header_named_dot_h_is_read_as_cpp() {
        let cpp =
            "#pragma once\nnamespace util {\nclass Buffer {\npublic:\n  int size() const;\n};\n}\n";
        assert_eq!(parsed_as("buf.h", cpp), Some("cpp"));
        let template = "template <typename T>\nT max(T a, T b);\n";
        assert_eq!(parsed_as("m.h", template), Some("cpp"));
        let std_header = "#include <vector>\nint f(void);\n";
        assert_eq!(parsed_as("v.h", std_header), Some("cpp"));
        // A quoted include names its header in a string literal, which the
        // other markers are read without: `x.hpp` still decides it.
        for include in [
            "#include \"widget.hpp\"",
            "#  include \"detail/impl.hh\" // local",
            "#include <boost/any.hpp>",
        ] {
            let text = format!("{include}\nint f(void);\n");
            assert_eq!(parsed_as("w.h", &text), Some("cpp"), "{text}");
        }
        for include in [
            "#include \"widget.h\"",
            "#include_next <stdio.h>",
            "#include HEADER",
        ] {
            let text = format!("{include}\nint f(void);\n");
            assert_eq!(parsed_as("w.h", &text), Some("c"), "{text}");
        }

        let c = "#ifndef A_H\n#define A_H\n#ifdef __cplusplus\nextern \"C\" {\n#endif\n\
                 /* a class of problems: see foo::bar in the docs */\n\
                 int class_count(void); // namespace-free\n\
                 static const char *s = \"std::string\";\n\
                 [[gnu::unused]] static int x;\n#include <stdio.h>\n#endif\n";
        assert_eq!(parsed_as("a.h", c), Some("c"), "{c}");
        // Other languages are never refined.
        assert_eq!(parsed_as("a.rs", cpp), Some("rust"));

        // The refinement reaches the highlighter: `class` is a C++ keyword.
        let keyword = HIGHLIGHT_NAMES
            .iter()
            .position(|n| *n == "keyword")
            .unwrap() as u8;
        let lines = highlight_lines(cpp, detect(Path::new("buf.h")));
        assert_eq!(style_of(&lines, "class"), Some(Some(keyword)), "{lines:?}");
    }

    /// Valid C that uses the C++ keywords as what they are in C — ordinary
    /// identifiers, and a `goto` label — is still C, in a `.c` file and a
    /// `.h` alike. Each of these used to read as C++ (and be parsed with the
    /// C++ grammar) on the keyword alone.
    #[test]
    fn c_that_uses_cpp_words_as_identifiers_stays_c() {
        let c = "\
struct node { int value; };
static int template, namespace;
int load(void);
int use(int ns) {
    template = load();
    namespace = ns;
    if (template < namespace) goto public;
    return namespace;
public:
    return template;
}
";
        assert_eq!(parsed_as("a.c", c), Some("c"));
        assert_eq!(parsed_as("a.h", c), Some("c"));
        // A struct's initializer and a function returning a struct are not
        // record bodies; a label in them is still a label.
        let c2 = "struct s make(void) {\nprotected:\n  return (struct s){0};\n}\n\
                  struct s v = {\npublic: 0 };\n";
        assert_eq!(parsed_as("b.c", c2), Some("c"));
    }

    /// The C++ shapes the tightened markers must still see.
    #[test]
    fn cpp_shapes_are_still_detected() {
        for (why, src) in [
            ("named namespace", "namespace util {\nint f();\n}\n"),
            ("anonymous namespace", "namespace {\nint helper();\n}\n"),
            ("nested namespace", "namespace a::b {\n}\n"),
            ("namespace alias", "namespace fs = files;\n"),
            ("inline namespace", "inline namespace v1 {\n}\n"),
            ("using-directive", "using namespace util;\n"),
            ("template", "template<typename T>\nT id(T x);\n"),
            ("template, spaced", "template <class T> struct Box;\n"),
            (
                "access label in a struct",
                "struct Buffer {\n  public:\n    int size;\n};\n",
            ),
            (
                "access label, brace on its own line",
                "struct Buffer\n{\nprivate:\n  int size;\n};\n",
            ),
            (
                "access label, one line",
                "typedef struct B { protected: int x; } B;\n",
            ),
            (
                "class head with an export macro",
                "class API Widget : Base\n{\npublic:\n};\n",
            ),
        ] {
            assert_eq!(parsed_as("x.h", src), Some("cpp"), "{why}: {src}");
        }
    }

    #[test]
    fn only_strings_comments_and_escapes_are_literal() {
        for name in LITERAL_STYLES {
            assert!(HIGHLIGHT_NAMES.contains(name), "{name} is not a style");
        }
        for (i, name) in HIGHLIGHT_NAMES.iter().enumerate() {
            let literal =
                name.starts_with("comment") || name.starts_with("string") || *name == "escape";
            assert_eq!(style_is_literal(i as u8), literal, "{name}");
        }
        assert!(!style_is_literal(u8::MAX));
    }

    /// The style index of a highlight name.
    fn style(name: &str) -> u8 {
        HIGHLIGHT_NAMES.iter().position(|n| *n == name).unwrap() as u8
    }

    /// SQL and Lean files are known by their extensions, and code fences by
    /// the tags models write for them.
    #[test]
    fn sql_and_lean_are_detected_by_path_and_fence() {
        assert_eq!(detect(Path::new("db/schema.sql")), Some("sql"));
        assert_eq!(detect(Path::new("init.PGSQL")), Some("sql"));
        assert_eq!(detect(Path::new("Mathlib/Order/Basic.lean")), Some("lean"));
        for tag in ["sql", "postgresql", "mysql", "sqlite", "plpgsql"] {
            assert_eq!(lang_for_fence(tag), Some("sql"), "{tag}");
        }
        assert_eq!(lang_for_fence("lean4"), Some("lean"));
        assert_eq!(lang_name("sql"), Some("SQL"));
        assert_eq!(lang_name("lean"), Some("Lean"));
    }

    /// Only whole capture names are renamed, an empty name drops the capture,
    /// and an `@` in a string literal is left alone.
    #[test]
    fn captures_are_renamed_by_their_whole_name() {
        let names = [("field", "property"), ("spell", ""), ("float", "number")];
        assert_eq!(
            rename_captures(
                "(a) @field (b) @fields \"@\" (c) @comment @spell (d) @float)",
                &names
            ),
            "(a) @property (b) @fields \"@\" (c) @comment  (d) @number)"
        );
    }

    /// tree-sitter-sequel's query, as clew loads it: a comment is a comment
    /// (its `@spell` capture, last, left it unstyled), numbers are numbers
    /// (its patterns for them never matched), booleans constants.
    #[test]
    fn sql_comments_numbers_and_booleans_are_styled() {
        let lines = highlight_lines(
            "-- totals\nSELECT 42, 2.5, 'x', TRUE FROM t WHERE a = 1;\n",
            Some("sql"),
        );
        assert_eq!(
            style_of(&lines, "-- totals"),
            Some(Some(style("comment"))),
            "{lines:?}"
        );
        assert_eq!(
            style_of(&lines, "42"),
            Some(Some(style("number"))),
            "{lines:?}"
        );
        assert_eq!(
            style_of(&lines, "2.5"),
            Some(Some(style("number"))),
            "{lines:?}"
        );
        assert_eq!(
            style_of(&lines, "'x'"),
            Some(Some(style("string"))),
            "{lines:?}"
        );
        assert_eq!(
            style_of(&lines, "TRUE"),
            Some(Some(style("constant.builtin"))),
            "{lines:?}"
        );
        assert_eq!(
            style_of(&lines, "SELECT"),
            Some(Some(style("keyword"))),
            "{lines:?}"
        );
    }

    /// Lean's declarations: their keyword, their name, a type, a comment.
    #[test]
    fn lean_keywords_and_names_are_styled() {
        let lines = highlight_lines(
            "-- note\ntheorem two : 1 + 1 = 2 := rfl\nstructure Point where\n  x : Nat\n",
            Some("lean"),
        );
        assert_eq!(
            style_of(&lines, "-- note"),
            Some(Some(style("comment"))),
            "{lines:?}"
        );
        assert_eq!(
            style_of(&lines, "theorem"),
            Some(Some(style("keyword"))),
            "{lines:?}"
        );
        assert_eq!(
            style_of(&lines, "two"),
            Some(Some(style("function"))),
            "{lines:?}"
        );
        assert_eq!(
            style_of(&lines, "Point"),
            Some(Some(style("type"))),
            "{lines:?}"
        );
        assert_eq!(
            style_of(&lines, "2"),
            Some(Some(style("number"))),
            "{lines:?}"
        );
    }

    /// A declaration carrying what the grammar does not take — attribute
    /// arguments, an instance's priority — and one in an indented `mutual`
    /// block: its keyword and its name drawn as such, its text as written.
    #[test]
    fn lean_declarations_with_attribute_arguments_are_styled() {
        let src = "@[to_additive (attr := simp)]\ntheorem a4 : True := trivial\n\
                   instance (priority := 100) a10 : Inhabited Nat := ⟨0⟩\n\
                   mutual\n  def isEven : Nat → Bool\n    | _ => true\nend\n";
        let lines = highlight_lines(src, Some("lean"));
        assert_eq!(
            style_of(&lines, "theorem"),
            Some(Some(style("keyword"))),
            "{lines:?}"
        );
        assert_eq!(
            style_of(&lines, "a4"),
            Some(Some(style("function"))),
            "{lines:?}"
        );
        assert_eq!(
            style_of(&lines, "a10"),
            Some(Some(style("function"))),
            "{lines:?}"
        );
        assert_eq!(
            style_of(&lines, "isEven"),
            Some(Some(style("function"))),
            "{lines:?}"
        );
        // Drawn as written: the arguments are there.
        let text: String = lines[0].spans.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(text, "@[to_additive (attr := simp)]");
        assert_eq!(lines.len(), src.lines().count());
    }

    /// Lean's names with subscripts and script letters are names, one span
    /// each (`h₁`, `Group₁`, `𝕜`), and a comment nested in a module doc
    /// leaves the rest of it a comment, not code.
    #[test]
    fn lean_subscripted_names_and_nested_comments_are_styled_whole() {
        let src = "/-!\n```\n/-- Copy. -/\nprotected def copy := 1\n```\n-/\n\
                   theorem t (h₁ : a = b) (𝕜 : Type) : Group₁ 𝕜 := h₁\n";
        let lines = highlight_lines(src, Some("lean"));
        let spans = |n: usize| -> Vec<(&str, Option<u8>)> {
            lines[n]
                .spans
                .iter()
                .map(|(t, s)| (t.as_str(), *s))
                .collect()
        };
        assert_eq!(
            spans(3),
            [("protected def copy := 1", Some(style("comment")))],
            "{lines:?}"
        );
        let names: Vec<&str> = spans(6)
            .into_iter()
            .filter(|(_, s)| s.is_some())
            .map(|(t, _)| t)
            .collect();
        for name in ["h₁", "𝕜", "Group₁"] {
            assert!(names.contains(&name), "{name}: {:?}", spans(6));
        }
    }

    /// Each span of `lines` whose text is `text`, with its style's name.
    fn styles_of<'a>(lines: &'a [HlLine], text: &str) -> Vec<Option<&'a str>> {
        lines
            .iter()
            .flat_map(|l| &l.spans)
            .filter(|(t, _)| t == text)
            .map(|(_, s)| s.map(|s| HIGHLIGHT_NAMES[s as usize]))
            .collect()
    }

    /// Lean's reserved words are keywords wherever the grammar lost its
    /// place (`termination_by` was drawn as a variable, `mutual` as a
    /// built-in function, `show … from` as a function and a variable);
    /// a name holding one (`show_term`, `Foo.mutual`, `«show»`), a tactic
    /// (`simp`), and one in a string or a comment are not.
    #[test]
    fn lean_reserved_words_are_keywords_wherever_the_grammar_lost_its_place() {
        let src = "def bar : Nat → Nat\n  | 0 => 1\n  | n + 1 => bar n\ntermination_by n => n\ndecreasing_by simp_wf\n\n\
                   example : True := show True from trivial\n\n\
                   mutual\n  def a : Nat := 1\nend\n\n\
                   def x := show_term Foo.mutual «show» from_nat -- show\n\
                   def s := \"from\"\n";
        let lines = highlight_lines(src, Some("lean"));
        for word in ["termination_by", "decreasing_by", "show", "from", "mutual"] {
            assert_eq!(
                styles_of(&lines, word)[0],
                Some("keyword"),
                "{word}: {lines:?}"
            );
        }
        let at = src.lines().position(|l| l.contains("show_term")).unwrap();
        let names = &lines[at];
        let names = std::slice::from_ref(names);
        for name in ["show_term", "mutual", "«show»", "from_nat"] {
            let styles: Vec<_> = names
                .iter()
                .flat_map(|l| &l.spans)
                .filter(|(t, _)| t.contains(name))
                .map(|(_, s)| s.map(|s| HIGHLIGHT_NAMES[s as usize]))
                .collect();
            assert!(!styles.is_empty(), "{name}: {names:?}");
            assert!(
                styles.iter().all(|s| *s != Some("keyword")),
                "{name}: {names:?}"
            );
        }
        assert!(
            styles_of(&lines, "simp_wf")
                .iter()
                .all(|s| *s != Some("keyword"))
        );
        assert_eq!(styles_of(&lines, "-- show"), [Some("comment")]);
        assert_eq!(styles_of(&lines, "\"from\""), [Some("string")]);
    }

    /// Mathlib's notation the grammar does not know is drawn as the
    /// operators it knows are: `fun x ↦ x` with `x` a parameter (it was a
    /// constructor), `∈ ↑ ⁻¹ ⨅ •` operators, `Type*` read; a letter
    /// (`ᵒᵖ`) is not styled, and every line is its source's text.
    #[test]
    fn lean_notation_the_grammar_does_not_know_is_drawn_as_operators() {
        let src = "example (f : ℕ → ℕ) := fun x ↦ f x\n\
                   theorem t {α : Type*} (s : Set α) (a : α) (h : a ∈ s) : ↑n = x⁻¹ • ⨅ i, g i := by\n  simp\n\
                   def op := Cᵒᵖ\n";
        let lines = highlight_lines(src, Some("lean"));
        let texts: Vec<String> = lines
            .iter()
            .map(|l| l.spans.iter().map(|(t, _)| t.as_str()).collect())
            .collect();
        assert_eq!(texts, src.lines().collect::<Vec<_>>());
        assert_eq!(
            styles_of(&lines, "x")[0],
            Some("variable.parameter"),
            "{lines:?}"
        );
        for op in ["↦", "∈", "↑", "⁻¹", "•", "⨅"] {
            assert_eq!(
                styles_of(&lines, op).first(),
                Some(&Some("operator")),
                "{op}: {lines:?}"
            );
        }
        assert!(
            lines[3].spans.iter().all(|(t, s)| !t.contains('ᵒ')
                || s.map(|s| HIGHLIGHT_NAMES[s as usize]) != Some("operator")),
            "{lines:?}"
        );
    }

    /// A file's highlighting, each span shown with its style's name (HL_LANG,
    /// HL_FILE): a tool for reading what a grammar and its query make of a
    /// real file, not a check.
    #[test]
    #[ignore = "a look at the highlighting of a file (HL_LANG, HL_FILE)"]
    fn probe_the_highlighting_of_a_file() {
        let (Ok(lang), Ok(file)) = (std::env::var("HL_LANG"), std::env::var("HL_FILE")) else {
            return;
        };
        let source = std::fs::read_to_string(file).unwrap();
        let key = lang_for_fence(&lang).unwrap_or("text");
        for (n, line) in highlight_lines(&source, Some(key)).iter().enumerate() {
            let spans: Vec<String> = line
                .spans
                .iter()
                .map(|(text, style)| match style {
                    Some(s) => format!("[{text}|{}]", HIGHLIGHT_NAMES[*s as usize]),
                    None => text.clone(),
                })
                .collect();
            println!("{:4} {}", n + 1, spans.concat());
        }
    }

    /// Lean is highlighted a command at a time: a command the grammar does
    /// not know draws the lines after it as what they are, not as one
    /// expression. Every line is there, once.
    #[test]
    fn a_lean_command_the_grammar_cannot_read_does_not_spread() {
        let src = "assert_not_exists Field\n\ntheorem t : True := trivial\n-- done\n";
        let lines = highlight_lines(src, Some("lean"));
        assert_eq!(lines.len(), src.lines().count());
        assert_eq!(
            style_of(&lines, "theorem"),
            Some(Some(style("keyword"))),
            "{lines:?}"
        );
        assert_eq!(
            style_of(&lines, "-- done"),
            Some(Some(style("comment"))),
            "{lines:?}"
        );
        let text: Vec<String> = lines
            .iter()
            .map(|l| l.spans.iter().map(|(t, _)| t.as_str()).collect())
            .collect();
        assert_eq!(text, src.lines().collect::<Vec<_>>());
    }

    #[test]
    fn shared_namespaces_follow_the_runtime() {
        assert!(Lang::Tsx.shares_namespace_with(Lang::TypeScript));
        assert!(Lang::JavaScript.shares_namespace_with(Lang::Tsx));
        assert!(Lang::Cpp.shares_namespace_with(Lang::C));
        assert!(Lang::Go.shares_namespace_with(Lang::Go));
        assert!(!Lang::Go.shares_namespace_with(Lang::JavaScript));
        assert!(!Lang::Rust.shares_namespace_with(Lang::C));
    }
}

#[cfg(test)]
mod frontend_tests {
    use super::*;

    /// Each word of `src` read as `key` is, with the style it is drawn in.
    fn words(src: &str, key: &'static str) -> Vec<(String, &'static str)> {
        highlight_lines(src, Some(key))
            .into_iter()
            .flat_map(|l| l.spans)
            .filter(|(t, _)| !t.trim().is_empty())
            .map(|(t, s)| {
                (
                    t.trim().to_string(),
                    s.map_or("-", |i| HIGHLIGHT_NAMES[i as usize]),
                )
            })
            .collect()
    }

    /// The style of the first span reading exactly `word`.
    fn style(words: &[(String, &'static str)], word: &str) -> &'static str {
        words
            .iter()
            .find(|(t, _)| t == word)
            .unwrap_or_else(|| panic!("no span {word:?} in {words:?}"))
            .1
    }

    /// Prints each word of the Blood file `BLOOD_WORDS` names with the
    /// style it is drawn in.
    #[test]
    #[ignore = "prints the styles of the file BLOOD_WORDS names"]
    fn print_blood_words() {
        let Ok(path) = std::env::var("BLOOD_WORDS") else {
            return;
        };
        let text = std::fs::read_to_string(path).unwrap();
        for line in highlight_lines(&text, Some("blood")) {
            let said: Vec<String> = line
                .spans
                .iter()
                .filter(|(t, _)| !t.trim().is_empty())
                .map(|(t, s)| {
                    format!(
                        "{}:{}",
                        t.trim(),
                        s.map_or("-", |i| HIGHLIGHT_NAMES[i as usize])
                    )
                })
                .collect();
            println!("{}", said.join("  "));
        }
    }

    /// Blood is drawn in its parts: its keywords, a namespace's path, what
    /// a declaration names — a function named through a type its type and
    /// then its own name — a call and a method's, a type (a built-in one,
    /// one through a namespace), a variant where it is declared and where
    /// it builds a value, a constant, an attribute, a parameter, text with
    /// what it takes from a name, and both comments.
    #[test]
    fn blood_is_drawn_in_its_parts() {
        let src = include_str!("../tests/fixtures/langs/a.blood");
        let w = words(src, "blood");
        for keyword in [
            "namespace",
            "pub",
            "priv",
            "const",
            "struct",
            "enum",
            "trait",
            "impl",
            "for",
            "fn",
            "fails",
            "needs",
            "let",
            "in",
            "if",
            "fail",
            "service",
            "test",
            "assert",
        ] {
            assert_eq!(style(&w, keyword), "keyword", "{keyword}");
        }
        assert_eq!(style(&w, "shop"), "module");
        assert_eq!(style(&w, "cart"), "module");
        assert_eq!(styles(&w, "MAX_LINES"), ["constant", "constant"]);
        assert_eq!(styles(&w, "Line")[0], "type", "its declaration");
        assert_eq!(style(&w, "Priced"), "type");
        assert_eq!(style(&w, "Store"), "type");
        assert_eq!(style(&w, "Open"), "constructor");
        assert_eq!(style(&w, "Paid"), "constructor");
        assert_eq!(style(&w, "Self"), "type.builtin");
        assert_eq!(style(&w, "u64"), "type.builtin");
        assert_eq!(style(&w, "str"), "type.builtin");
        // `fn Line.new`: the type, then the function; `Line.new("apple")`
        // a method called.
        assert_eq!(
            styles(&w, "new"),
            ["function.definition", "function.method", "function.method"]
        );
        assert_eq!(styles(&w, "sum")[0], "function.definition");
        assert_eq!(styles(&w, "first"), ["function.definition", "function"]);
        assert_eq!(styles(&w, "total")[0], "function.definition");
        assert_eq!(styles(&w, "total")[1], "variable", "a local of the name");
        assert!(styles(&w, "total").contains(&"function.method"));
        assert_eq!(styles(&w, "sku")[0], "property", "a field");
        assert!(styles(&w, "sku").contains(&"variable.parameter"));
        assert_eq!(styles(&w, "qty")[0], "property");
        // `std.Malformed`: a type through a namespace.
        assert_eq!(style(&w, "Malformed"), "type");
        assert_eq!(style(&w, "Stdio"), "type");
        assert_eq!(style(&w, "@"), "attribute");
        assert_eq!(style(&w, "derive"), "attribute");
        assert_eq!(style(&w, "Eq"), "type");
        assert_eq!(style(&w, "\"apple\""), "string");
        assert_eq!(style(&w, "0u64"), "number");
        assert_eq!(style(&w, "/// One line of a cart."), "comment");
        for sign in ["=", "*", "+", "->", "=="] {
            assert_eq!(style(&w, sign), "operator", "{sign}");
        }
        // The signs around a type's arguments are brackets; alone, `>`
        // compares.
        assert_eq!(style(&w, "<"), "punctuation.bracket");
        assert_eq!(styles(&w, ">"), ["punctuation.bracket", "operator"]);
        // A name a text takes its value from is code, not text.
        let w = words("const S: str = \"a $name b\" // why\n", "blood");
        assert_eq!(style(&w, "$name"), "embedded");
        assert_eq!(style(&w, "// why"), "comment");
        assert_eq!(style(&w, "\"a"), "string");
    }

    /// Dafny is drawn in its parts: its keywords (a specification's too),
    /// what a declaration names, a call, a member, a type, a datatype's
    /// constructor, an attribute — and the operators its grammar reads in
    /// its scanner and gives no node (`&&`, `<=`, `|`), as its `==` is; the
    /// `<` of a type's arguments a bracket, as its `>` is.
    #[test]
    fn dafny_is_drawn_in_its_parts() {
        let src = "module Shop {\n  import opened Util\n  datatype Line = Line(name: string, qty: nat)\n  function {:opaque} Total(lines: seq<Line>): nat\n    requires |lines| <= 9 && Cheap(lines)\n    decreases lines\n  {\n    if lines == [] then 0 else lines[0].qty + Total(lines[1..])\n  }\n  class Cart {\n    var rate: nat\n    method Pay(c: Cart) returns (due: nat) {\n      due := c.Price(2) + Double(rate); // twice\n      print \"due\", due;\n    }\n  }\n}\n";
        let w = words(src, "dafny");
        for keyword in [
            "module",
            "import",
            "opened",
            "datatype",
            "function",
            "requires",
            "decreases",
            "if",
            "then",
            "else",
            "class",
            "var",
            "method",
            "returns",
            "print",
        ] {
            assert_eq!(style(&w, keyword), "keyword", "{keyword}");
        }
        assert_eq!(style(&w, "Shop"), "module");
        assert_eq!(style(&w, "Util"), "module");
        assert_eq!(styles(&w, "Line")[0], "type");
        assert_eq!(styles(&w, "Line")[1], "constructor");
        assert_eq!(styles(&w, "Total")[0], "function.definition");
        assert_eq!(styles(&w, "Total")[1], "function", "a call");
        assert_eq!(style(&w, "Cheap"), "function");
        assert_eq!(style(&w, "Double"), "function");
        assert_eq!(style(&w, "Price"), "function.method");
        assert_eq!(style(&w, "Pay"), "function.definition");
        assert_eq!(styles(&w, "qty")[1], "property", "a member read");
        assert_eq!(style(&w, "string"), "type.builtin");
        assert_eq!(style(&w, "seq"), "type.builtin");
        assert_eq!(style(&w, "Cart"), "type");
        assert_eq!(style(&w, "{:opaque}"), "attribute");
        assert_eq!(style(&w, "\"due\""), "string");
        assert_eq!(style(&w, "// twice"), "comment");
        assert_eq!(style(&w, "9"), "number");
        for sign in ["<=", "&&", "==", ":=", "+", "|"] {
            assert_eq!(style(&w, sign), "operator", "{sign}");
        }
        assert_eq!(style(&w, "<"), "punctuation.bracket");
        assert_eq!(style(&w, ">)"), "punctuation.bracket");
    }

    /// Solidity is drawn in its parts: its keywords, what a declaration
    /// names (a contract, a function, a modifier), a call and a member
    /// call, a type (an elementary one, and a mapping, built in), an event
    /// and an error as the types they declare, where emitted and reverted
    /// too, a NatSpec comment, a number with its unit, and its operators.
    #[test]
    fn solidity_is_drawn_in_its_parts() {
        let src = "pragma solidity ^0.8.24;\nimport {Math} from \"./Math.sol\";\n\
                   /// @notice A vault.\ncontract Vault is Owned {\n    \
                   event Paid(address who);\n    error Late(uint256 at);\n    \
                   mapping(address => uint256) public paid;\n    \
                   modifier onlyOwner() { _; }\n    \
                   function pay(address who) external payable onlyOwner returns (bool) {\n        \
                   if (block.timestamp > 1 days) revert Late(block.timestamp);\n        \
                   paid[who] += Math.min(msg.value, 10);\n        emit Paid(who);\n        \
                   return true; // done\n    }\n}\n";
        let w = words(src, "solidity");
        for keyword in [
            "pragma", "import", "from", "contract", "is", "event", "error", "public", "modifier",
            "function", "external", "payable", "returns", "if", "revert", "emit", "return",
        ] {
            assert_eq!(style(&w, keyword), "keyword", "{keyword}");
        }
        assert_eq!(style(&w, "Vault"), "type");
        assert_eq!(style(&w, "Owned"), "type");
        assert_eq!(styles(&w, "Paid"), ["type", "type"], "an event, emitted");
        assert_eq!(styles(&w, "Late"), ["type", "type"], "an error, reverted");
        assert_eq!(style(&w, "mapping"), "type.builtin");
        assert_eq!(style(&w, "days"), "keyword");
        assert_eq!(style(&w, "block"), "variable.builtin");
        assert_eq!(style(&w, "onlyOwner"), "function.definition");
        assert_eq!(styles(&w, "onlyOwner")[1], "function", "a modifier applied");
        assert_eq!(style(&w, "pay"), "function.definition");
        assert_eq!(style(&w, "min"), "function.method");
        assert_eq!(style(&w, "address"), "type.builtin");
        assert_eq!(style(&w, "uint256"), "type.builtin");
        assert_eq!(style(&w, "\"./Math.sol\""), "string");
        assert_eq!(style(&w, "/// @notice A vault."), "comment");
        assert_eq!(style(&w, "// done"), "comment");
        assert_eq!(style(&w, "10"), "number");
        assert_eq!(style(&w, "true"), "constant.builtin");
        for sign in ["=>", ">", "+="] {
            assert_eq!(style(&w, sign), "operator", "{sign}");
        }
    }

    /// Lua in its parts: keywords, a definition apart from a call and a
    /// method call, the standard library's tables as modules and its
    /// functions as builtins, `self`, an attribute, a label, a long string
    /// and a long comment.
    #[test]
    fn lua_is_drawn_in_its_parts() {
        let src = "local M = {}\nfunction M.total(items, ...)\n  local sum <const> = 0 -- c\n  for _, it in ipairs(items) do\n    if it.price == nil then goto skip end\n    sum = sum + it:price() // 2\n    ::skip::\n  end\n  return string.format(\"%d\", sum), self, nil, [[long]]\nend\n--[[ block ]]\nreturn M\n";
        let w = words(src, "lua");
        for keyword in [
            "local", "function", "for", "in", "do", "if", "then", "goto", "end", "return",
        ] {
            assert_eq!(style(&w, keyword), "keyword", "{keyword}");
        }
        assert_eq!(style(&w, "total"), "function.definition");
        assert_eq!(style(&w, "price"), "property", "a field read");
        assert_eq!(styles(&w, "price")[1], "function.method", "a method call");
        assert_eq!(style(&w, "ipairs"), "function.builtin");
        assert_eq!(style(&w, "string"), "module");
        assert_eq!(style(&w, "self"), "variable.builtin");
        assert_eq!(style(&w, "nil"), "constant.builtin");
        assert_eq!(style(&w, "const"), "attribute");
        assert_eq!(style(&w, "skip"), "label");
        assert_eq!(style(&w, "\"%d\""), "string");
        assert_eq!(style(&w, "[[long]]"), "string");
        assert_eq!(style(&w, "--[[ block ]]"), "comment");
        assert_eq!(style(&w, "-- c"), "comment");
        assert_eq!(style(&w, "0"), "number");
        for sign in ["==", "+", "//"] {
            assert_eq!(style(&w, sign), "operator", "{sign}");
        }
        assert_eq!(style(&w, "..."), "variable.parameter");
    }

    /// Swift is drawn in its parts: its keywords, what a declaration
    /// names, a call and a method call, a type, an attribute, a macro, an
    /// interpolation, a parameter's label and name.
    #[test]
    fn swift_is_drawn_in_its_parts() {
        let src = "import Foundation\n@MainActor\nopen class Cart: Priced {\n    private(set) var items: [Item] = []\n    func add(_ item: Item, at index: Int = 0) async throws -> Bool {\n        guard let first = items.first else { return false }\n        self.total(of: first)\n        let n = Item.free(\"map\\(index)\") // one\n        #expect(n != nil)\n        return items.contains { $0.name == \"x\" }\n    }\n}\n";
        let w = words(src, "swift");
        for keyword in [
            "import", "open", "class", "private", "var", "func", "async", "throws", "guard", "let",
            "else", "return",
        ] {
            assert_eq!(style(&w, keyword), "keyword", "{keyword}");
        }
        assert_eq!(style(&w, "Foundation"), "module");
        assert_eq!(style(&w, "Cart"), "type");
        assert_eq!(style(&w, "Priced"), "type");
        assert_eq!(style(&w, "add"), "function.definition");
        assert_eq!(style(&w, "total"), "function.method");
        assert_eq!(style(&w, "free"), "function.method");
        assert_eq!(style(&w, "self"), "variable.builtin");
        assert_eq!(style(&w, "MainActor"), "attribute");
        assert_eq!(style(&w, "expect"), "function.macro");
        assert_eq!(style(&w, "\\("), "punctuation.special");
        assert_eq!(style(&w, "nil"), "constant.builtin");
        assert_eq!(style(&w, "// one"), "comment");
        assert_eq!(style(&w, "0"), "number");
        assert_eq!(style(&w, "->"), "operator");
        assert_eq!(styles(&w, "items")[0], "property");
    }

    /// The styles of every span reading exactly `word`, in order.
    fn styles(words: &[(String, &'static str)], word: &str) -> Vec<&'static str> {
        words
            .iter()
            .filter(|(t, _)| t == word)
            .map(|(_, s)| *s)
            .collect()
    }

    #[test]
    fn a_tools_configuration_file_is_read_as_json_or_yaml_as_it_is_written() {
        assert_eq!(detect(Path::new("web/.babelrc")), Some("json"));
        assert_eq!(detect(Path::new(".eslintrc")), Some("json"));
        assert_eq!(detect(Path::new("settings.json5")), Some("json"));
        let json = "{\n  \"extends\": \"eslint:recommended\"\n}\n";
        let jsonc = "// the base\n{ \"semi\": false }\n";
        let yaml = "# shared\nextends: eslint:recommended\nrules:\n  semi: off\n";
        let list = "- a\n- b\n";
        assert_eq!(Lang::for_source("json", json), Some(Lang::Json));
        assert_eq!(Lang::for_source("json", jsonc), Some(Lang::Json));
        assert_eq!(Lang::for_source("json", "true\n"), Some(Lang::Json));
        assert_eq!(Lang::for_source("json", yaml), Some(Lang::Yaml));
        assert_eq!(Lang::for_source("json", list), Some(Lang::Yaml));
        assert_eq!(Lang::for_source("json", "---\na: 1\n"), Some(Lang::Yaml));
        let w = words(yaml, "json");
        assert_eq!(style(&w, "extends"), "property", "read as the YAML it is");
    }

    #[test]
    fn component_and_style_files_are_known_by_their_extensions() {
        for (file, key) in [
            ("App.vue", "vue"),
            ("Counter.svelte", "svelte"),
            ("index.astro", "astro"),
            ("theme.scss", "scss"),
            ("theme.less", "less"),
            ("vite.config.mts", "typescript"),
            ("server.cjs", "javascript"),
        ] {
            assert_eq!(detect(Path::new(file)), Some(key), "{file}");
        }
        for (fence, key) in [
            ("vue", "vue"),
            ("svelte", "svelte"),
            ("scss", "scss"),
            ("less", "less"),
            ("typescriptreact", "tsx"),
            ("javascriptreact", "javascript"),
            ("mjs", "javascript"),
            ("postcss", "css"),
        ] {
            assert_eq!(lang_for_fence(fence), Some(key), "{fence}");
        }
        for key in [
            "vue",
            "svelte",
            "astro",
            "scss",
            "less",
            "html",
            "javascript",
            "typescript",
            "tsx",
        ] {
            assert_eq!(highlight_error(key), None, "{key}");
        }
    }

    /// A Vue component reads as the three languages it is written in: its
    /// template's directives and expressions, its `<script setup lang="ts">`
    /// as TypeScript, and its `<style lang="scss">` as SCSS.
    #[test]
    fn a_vue_component_reads_as_its_template_script_and_style() {
        let w = words(
            "<template>\n  <button :title=\"label\" @click.prevent=\"save(item)\" v-if=\"open\">{{ count + 1 }}</button>\n</template>\n<script setup lang=\"ts\">\nlet count: number = 1\n</script>\n<style scoped lang=\"scss\">\n$c: red;\n.a { color: $c; }\n</style>\n",
            "vue",
        );
        assert_eq!(style(&w, "button"), "tag");
        assert_eq!(style(&w, "v-if"), "keyword", "a directive's name");
        assert_eq!(style(&w, "click"), "attribute", "the event it binds");
        assert_eq!(style(&w, "prevent"), "attribute", "its modifier");
        assert_eq!(
            style(&w, "save"),
            "function",
            "a directive's value is code, its call a call"
        );
        assert_eq!(style(&w, "label"), "variable");
        assert_eq!(style(&w, "{{"), "punctuation.special");
        assert_eq!(
            styles(&w, "count"),
            ["variable", "variable"],
            "an interpolation's name, and the script's"
        );
        assert_eq!(
            style(&w, "number"),
            "type.builtin",
            "lang=\"ts\" is TypeScript"
        );
        assert_eq!(
            styles(&w, "$c"),
            ["variable", "variable"],
            "lang=\"scss\" is SCSS"
        );
        assert_eq!(style(&w, "color"), "property");
    }

    #[test]
    fn a_svelte_component_reads_as_its_blocks_expressions_script_and_style() {
        let w = words(
            "<script lang=\"ts\">\nlet count: number = 0\n</script>\n{#if open}<p class={cls}>{count * 2}</p>{:else}<p>no</p>{/if}\n{#each items as item}{item.name}{/each}\n<style>p { color: red }</style>\n",
            "svelte",
        );
        assert_eq!(style(&w, "number"), "type.builtin");
        assert_eq!(styles(&w, "if"), ["keyword", "keyword"]);
        assert_eq!(style(&w, "each"), "keyword");
        assert_eq!(style(&w, "else"), "keyword");
        assert_eq!(style(&w, "cls"), "variable", "an attribute's {{value}}");
        assert_eq!(style(&w, "*"), "operator", "an expression tag's expression");
        assert_eq!(style(&w, "name"), "property");
        assert_eq!(style(&w, "color"), "property", "its <style> is CSS");
    }

    #[test]
    fn an_astro_components_frontmatter_is_typescript_and_its_script_too() {
        let src = "---\nimport Card from '../components/Card.astro'\nconst title: string = 'Hi'\n---\n<h1>{title}</h1>\n<script>\nlet n: number = 1\n</script>\n";
        let lines = highlight_lines(src, Some("astro"));
        assert_eq!(
            lines.len(),
            src.lines().count(),
            "one highlighted line per line"
        );
        let w = words(src, "astro");
        assert_eq!(
            styles(&w, "---"),
            ["punctuation.delimiter", "punctuation.delimiter"]
        );
        assert_eq!(style(&w, "import"), "keyword");
        assert_eq!(style(&w, "string"), "type.builtin");
        assert_eq!(style(&w, "h1"), "tag");
        assert_eq!(
            style(&w, "number"),
            "type.builtin",
            "an Astro <script> is TypeScript"
        );
        // No frontmatter: the whole file is markup.
        let w = words("<p>hi</p>\n", "astro");
        assert_eq!(style(&w, "p"), "tag");
    }

    /// A page's scripts and styles are each read as theirs: JavaScript, CSS,
    /// JSON for a data block; a template's text is left alone.
    #[test]
    fn a_pages_scripts_and_styles_are_read_as_their_languages() {
        let w = words(
            "<script>let x = 1</script>\n<style>a { color: red }</style>\n<script type=\"application/json\">{\"a\": 1}</script>\n<script type=\"text/template\"><b>x</b></script>\n<script type=\"module\">import a from 'b'</script>\n",
            "html",
        );
        assert_eq!(style(&w, "let"), "keyword");
        assert_eq!(style(&w, "color"), "property");
        assert_eq!(style(&w, "\"a\""), "string");
        assert_eq!(style(&w, "<b>x</b>"), "-", "a template's text stays text");
        assert_eq!(style(&w, "import"), "keyword", "a module is JavaScript");
    }

    /// CSS-in-JS, lit's html and sql templates are read as their languages,
    /// in any order in a file, a `${…}` in a declaration leaving it whole.
    #[test]
    fn tagged_templates_are_read_as_the_language_their_tag_names() {
        let w = words(
            "const t = html`<p class=\"a\">hi</p>`;\nconst B = styled.div`\n  color: red;\n  margin: ${(p) => p.m}px;\n`;\nconst q = sql`SELECT * FROM users WHERE id = ${id}`;\nconst g = css`display: flex;`;\nconst L = styled(Link).attrs({})`gap: 1px;`;\n",
            "tsx",
        );
        assert_eq!(style(&w, "p"), "tag", "html`…`");
        assert_eq!(style(&w, "color"), "property", "styled.div`…`");
        assert_eq!(
            style(&w, "margin"),
            "property",
            "a declaration a ${{…}} splits"
        );
        assert_eq!(style(&w, "SELECT"), "keyword", "sql`…`");
        assert_eq!(style(&w, "display"), "property", "css`…`");
        assert_eq!(style(&w, "gap"), "property", "styled(X).attrs(…)`…`");
        assert_eq!(style(&w, "m"), "property", "the ${{…}} stays code");
    }

    #[test]
    fn scss_and_less_read_their_own_syntax() {
        let w = words(
            "@use 'sass:math';\n$gap: 4px;\n@mixin pad($n) { padding: $n * $gap; }\n.card { @include pad(2); &__title { color: darken($c, 10%); } }\n// note\n",
            "scss",
        );
        assert_eq!(style(&w, "@use"), "keyword");
        assert_eq!(style(&w, "$gap"), "variable", "a variable declared");
        assert_eq!(style(&w, "@mixin"), "keyword");
        assert_eq!(style(&w, "@include"), "keyword");
        assert_eq!(style(&w, "darken"), "function");
        assert_eq!(style(&w, "// note"), "comment");
        let w = words(
            "@gap: 4px;\n.card { padding: @gap; &:hover { color: blue; } }\n// note\n",
            "less",
        );
        assert_eq!(styles(&w, "@gap"), ["variable", "variable"]);
        assert_eq!(style(&w, "padding"), "property");
        assert_eq!(style(&w, "// note"), "comment");
    }
}
