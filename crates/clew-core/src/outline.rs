//! Symbol outline extraction using tree-sitter tags queries.
//!
//! [`extract`] returns the wire [`Symbol`]s; [`extract_located`] and
//! [`located_in`] add what the syntax tree knows and the wire type does not —
//! where a declaration really starts, whether a function has a body (and its
//! span), and which container a Rust method sits in. [`analyze`] reads the
//! outline, the imports and the call sites off ONE parse, for callers that
//! need all three.

use std::collections::HashMap;
use std::hash::Hash;

use streaming_iterator::StreamingIterator;
use tree_sitter::{Node, QueryCursor, Tree};

use crate::highlight::{Lang, QueryError};

// The outline entry is the protocol's wire type: `name`, `kind` ("function",
// "struct", "class", …), `line` (1-based line the definition's tag starts on —
// its name's line) and `end_line` (1-based last line of the WHOLE definition,
// body included, so "which symbol is the caret in" works anywhere in a body;
// see `located_in` for the grammars whose tag stops short of the body).
// Shared so there is no conversion at the wire.
pub use clew_protocol::Symbol;

/// Ordinal of `target` among same-name functions/methods in `symbols`: how
/// many same-name callables appear before it (by line). This is the identity
/// component `explain::Node::Function` uses to keep a file's same-name methods
/// (different impls' `new`, `default`, …) apart.
///
/// The reference definition, for ONE symbol (a linear scan). Everything that
/// numbers many items at once goes through [`Ordinals`], which is tested to
/// agree with this at every index.
pub fn fn_ordinal(symbols: &[Symbol], target: &Symbol) -> u32 {
    work::add(symbols.len());
    symbols
        .iter()
        .filter(|s| is_callable(&s.kind) && s.name == target.name && s.line < target.line)
        .count() as u32
}

/// `fn_ordinal` for every entry of `symbols`, in one pass: `out[i]` equals
/// `fn_ordinal(symbols, &symbols[i])` for EVERY `i`, with no exception carved
/// out for non-callables — a divergence there would be a silent drift between
/// the two definitions, and the ordinal is a cache identity (it keys
/// `explain::Node::Function`, chosen over the line number precisely so the
/// explanation cache survives edits). A wrong ordinal does not look wrong, it
/// just mis-keys or invalidates a cached explanation.
///
/// Exists because calling `fn_ordinal` inside a loop over the same list is
/// O(symbols²): on a file with thousands of callables the per-frame outline
/// view stalled the UI thread for ~100 ms per frame. This is O(n log n) and
/// allocates once per distinct name.
///
/// This is THE way to number a whole outline: the explain gatherer assigns its
/// `Node::Function` ordinals with it, and the outline view is meant to hoist it
/// above its loop instead of calling `fn_ordinal` per row. The equality
/// asserted above is what makes that substitution safe — the ordinal keys a
/// cache, so a substitution that shifted it would silently orphan every stored
/// explanation for the file.
///
/// Makes no assumption about `symbols` being ordered — `extract` sorts by line,
/// but this must not silently break for a list that arrives any other way, so
/// the per-name lines are sorted here rather than assumed ascending.
pub fn fn_ordinals(symbols: &[Symbol]) -> Vec<u32> {
    let ordinals = Ordinals::new(
        symbols
            .iter()
            .map(|s| (s.name.as_str(), is_callable(&s.kind), s.line)),
    );
    symbols
        .iter()
        .map(|s| ordinals.of(&s.name.as_str(), s.line))
        .collect()
}

/// The same-name ordinal over any list of items, grouped by any key: the
/// numbering behind [`fn_ordinals`] (grouped by name, within one file) and the
/// call graph's `SymKey`s (grouped by file and name, across a project).
///
/// An item's ordinal is how many of its group's CALLABLE items sit on a
/// strictly earlier line — so callables sharing a line share an ordinal, and
/// an item that is not callable itself is numbered against the callables
/// around it, exactly as [`fn_ordinal`] counts. There is one implementation
/// because the ordinal is a cache and edge identity: two that disagreed would
/// not look wrong, they would silently orphan stored explanations and move
/// call-graph edges onto the wrong function.
pub(crate) struct Ordinals<K> {
    /// Per group, the lines of its callables, ascending.
    lines: HashMap<K, Vec<usize>>,
}

impl<K: Hash + Eq> Ordinals<K> {
    /// Index `items`, each `(group, is_callable, line)`, in any order.
    pub(crate) fn new(items: impl IntoIterator<Item = (K, bool, usize)>) -> Self {
        let mut lines: HashMap<K, Vec<usize>> = HashMap::new();
        for (group, callable, line) in items {
            if callable {
                lines.entry(group).or_default().push(line);
            }
        }
        for l in lines.values_mut() {
            l.sort_unstable();
        }
        Ordinals { lines }
    }

    /// The ordinal of an item of `group` declared on `line`.
    pub(crate) fn of(&self, group: &K, line: usize) -> u32 {
        self.lines.get(group).map_or(0, |lines| {
            // Strictly-less, so same-line callables share an ordinal.
            lines.partition_point(|l| {
                work::add(1);
                *l < line
            }) as u32
        })
    }
}

/// Whether a symbol kind is a callable (a function or a method) — or a
/// Lean theorem, a proof read as a function is: what Explain explains and
/// the outline numbers among a file's same-name functions. A proof file was
/// explained as a list of its theorems' names. So is a document's passage
/// ([`crate::passages`]), which refers to others as a function calls them.
pub fn is_callable(kind: &str) -> bool {
    matches!(kind, "function" | "method" | "theorem") || crate::passages::is_passage(kind)
}

/// The symbol kinds that are types.
pub const TYPE_KINDS: &[&str] = &[
    "struct",
    "class",
    "enum",
    "interface",
    "trait",
    // A Dart mixin: what a class is declared `with`.
    "mixin",
    "type",
    "union",
    // A SQL table (or view) is a type of the schema, and its foreign keys
    // (what it selects from) are its references; a Lean inductive type is an
    // algebraic data type.
    "table",
    "view",
    "inductive",
];

/// What else Lean declares: neither run or proved as a function or theorem
/// is, nor a type — an instance of a class, an axiom, an example, a
/// notation or macro.
const LEAN_BLOCK_KINDS: &[&str] = &["instance", "axiom", "example", "constant", "macro"];

/// How many lines a constant has at least to be a block of its own: a
/// table, a schema, a page of settings — not a number by its name.
const BLOCK_CONSTANT_LINES: usize = 3;

/// Whether `s` of `symbols`, a `lang` file's, is a block explained as it
/// stands though it is no type ([`TYPE_KINDS`]) and nothing that runs: what
/// else Lean declares, an extension or an `impl`, a macro, a trigger, a
/// constant of several lines, a module. Not a module that is all there is
/// of its file, which the file's own explanation is of, nor Rust's `mod
/// tests`.
pub fn is_block(lang: &str, symbols: &[Symbol], s: &Symbol) -> bool {
    let kind = s.kind.as_str();
    if lang == "lean" {
        return LEAN_BLOCK_KINDS.contains(&kind);
    }
    let lines = s.end_line.saturating_sub(s.line) + 1;
    match kind {
        "trigger" => true,
        // (An environment is a LaTeX document's: `\\newenvironment`.)
        "impl" | "extension" | "macro" | "environment" => lines > 1,
        "constant" | "static" => lines >= BLOCK_CONSTANT_LINES,
        "module" => {
            let within = |a: &Symbol, b: &Symbol| b.line <= a.line && a.end_line <= b.end_line;
            lines > 1
                && !(matches!(lang, "rust" | "rattle")
                    && matches!(s.name.as_str(), "tests" | "test"))
                && !symbols.iter().all(|o| within(o, s) || within(s, o))
        }
        _ => false,
    }
}

/// What a block ([`is_block`]) of `kind` is called in `lang`, where its
/// outline's word for it is another language's: a Lean notation is a macro
/// to the outline, Swift's extension an `impl`.
pub fn block_word<'a>(lang: &str, kind: &'a str) -> &'a str {
    match (kind, lang) {
        ("macro", "lean") => "notation",
        ("impl", "swift" | "dart" | "kotlin" | "scala") => "extension",
        ("impl", _) => "implementation",
        ("module", "solidity") => "library",
        ("module", "csharp" | "php" | "cpp" | "typescript" | "tsx" | "blood") => "namespace",
        ("static", _) => "constant",
        _ => kind,
    }
}

/// A work counter for the complexity tests: a hot loop reports its units of
/// work, and a test asserts a bound on the COUNT — which a loaded CI machine
/// cannot blow the way it can blow a wall-clock budget, and which fails for
/// the real reason (the loop went quadratic) rather than a slow box. Outside
/// test builds `add` is an empty inline function.
pub(crate) mod work {
    #[cfg(test)]
    thread_local! {
        static DONE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// Record `n` units of work on this thread.
    #[inline(always)]
    pub(crate) fn add(n: usize) {
        #[cfg(test)]
        DONE.with(|d| d.set(d.get().saturating_add(n)));
        #[cfg(not(test))]
        let _ = n;
    }

    /// Run `f`, returning its result and the work it recorded. Per thread, so
    /// tests running in parallel do not count each other's work.
    #[cfg(test)]
    pub(crate) fn measure<T>(f: impl FnOnce() -> T) -> (T, usize) {
        let before = DONE.with(std::cell::Cell::get);
        let out = f();
        (out, DONE.with(std::cell::Cell::get) - before)
    }
}

/// The syntactic container a Rust method is declared in, where it changes
/// what the method means for the API surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    /// Declared in a `trait { … }` body: as public as the trait.
    Trait,
    /// Declared in an `impl Trait for Type { … }` block: part of the type's
    /// API through the trait, although it carries no `pub`.
    TraitImpl,
    /// Declared in an inherent `impl Type { … }` block.
    Impl,
}

/// Field-wise equality for the wire [`Symbol`], which derives no `PartialEq`
/// (the protocol crate keeps its types minimal).
pub fn same_symbol(a: &Symbol, b: &Symbol) -> bool {
    a.name == b.name && a.kind == b.kind && a.line == b.line && a.end_line == b.end_line
}

/// A symbol plus the structural facts the wire [`Symbol`] does not carry,
/// read off the same syntax tree.
#[derive(Debug, Clone)]
pub struct Located {
    pub symbol: Symbol,
    /// Byte range of the complete declaration, including its body. Unlike
    /// line ranges, these distinguish declarations sharing a source line.
    pub declaration: (usize, usize),
    /// End of the declaration's signature, before its syntactic body.
    pub signature_end: usize,
    /// Access of a C++ class/struct member, read from its containing syntax
    /// list's access labels rather than braces in source text.
    pub cpp_public: Option<bool>,
    /// 1-based line where the complete declaration starts — where its doc
    /// comment ends and its modifiers sit. For a GNU-style C definition
    /// (`static int` on one line, `foo(void)` on the next) that is the line
    /// ABOVE the name; for a C++ template the `template <…>` line; otherwise
    /// `symbol.line`.
    pub decl_line: usize,
    /// 1-based inclusive `(first, last)` lines of the whole definition
    /// including its body, or `None` for a declaration that has no body: a
    /// C/C++ prototype, an abstract or interface method, a TypeScript
    /// overload signature. Read off the tree, so unlike brace counting it is
    /// not fooled by braces in strings or comments, and a prototype never
    /// borrows the body of whatever function follows it.
    pub body: Option<(usize, usize)>,
    /// The container that changes a member's meaning (Rust methods only).
    pub container: Option<Container>,
    /// Who the definition belongs to (see [`Owner`]).
    pub owner: Owner,
    /// A method read and written as an attribute, never called: a Python
    /// `@property` (a `@cached_property`, a property's `@x.setter`). A
    /// call graph sees no call of it, and that says nothing of its use.
    pub accessed: bool,
    /// A C or C++ function of its file alone (internal linkage): declared
    /// `static` outside a class, or in an anonymous namespace. No other
    /// file's call reaches it, whatever it declares.
    pub internal: bool,
    /// A C++ function no C code can call: a template, a class's member, an
    /// operator or destructor, or one of a named namespace (inside it, or
    /// named through it, `test::fclose`) not declared `extern "C"`. A C
    /// file's `printf(…)` is libc's, never `fmt::printf`.
    pub cpp_only: bool,
}

/// Whether the C or C++ function `def` (its declarator, or any node of its
/// declaration) is its file's alone: `static` outside a class — a class's
/// `static` member is the class's, reached from anywhere — or declared in an
/// anonymous namespace.
fn file_local(def: Node, lang: Lang, source: &str) -> bool {
    if lang == Lang::Swift {
        return crate::swift::file_local(def, source);
    }
    if matches!(lang, Lang::Java | Lang::Kotlin | Lang::Scala | Lang::CSharp) {
        return class_private(def, lang, source);
    }
    if lang == Lang::Lua {
        return crate::lua::is_local(def);
    }
    if !matches!(lang, Lang::C | Lang::Cpp) {
        return false;
    }
    let Some(decl) = std::iter::successors(Some(def), |n| n.parent())
        .find(|n| matches!(n.kind(), "function_definition" | "declaration"))
    else {
        return false;
    };
    let in_class = decl
        .parent()
        .is_some_and(|p| p.kind() == "field_declaration_list");
    let mut cursor = decl.walk();
    let is_static = !in_class
        && decl.children(&mut cursor).any(|c| {
            c.kind() == "storage_class_specifier" && source.get(c.byte_range()) == Some("static")
        });
    is_static
        || std::iter::successors(decl.parent(), |n| n.parent())
            .any(|n| n.kind() == "namespace_definition" && n.child_by_field_name("name").is_none())
}

/// Whether the Java, Kotlin, Scala or C# definition at `def` is its file's
/// alone: declared `private` (Scala's `private[this]` too, never a package's
/// `private[os]`), or a member of a class declared so — a nested one's, or
/// a Kotlin file's own (Scala's top-level `private class` is its package's),
/// but for an override, which the class's public base reaches — in Java,
/// Scala and C#, which implement a member with no `override` said, any of a
/// class that names a base. A C# partial class spans files: its members are
/// none's alone.
fn class_private(def: Node, lang: Lang, source: &str) -> bool {
    let modifiers = |n: Node| -> Vec<&str> {
        let mut cursor = n.walk();
        n.children(&mut cursor)
            .filter(|c| matches!(c.kind(), "modifiers" | "modifier"))
            .flat_map(|c| source.get(c.byte_range()).unwrap_or("").split_whitespace())
            .collect()
    };
    let private = |n: Node| {
        modifiers(n)
            .iter()
            .any(|m| matches!(*m, "private" | "private[this]"))
    };
    let class_like = |n: Node| {
        matches!(
            n.kind(),
            "class_declaration"
                | "object_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration"
                | "struct_declaration"
                | "class_definition"
                | "object_definition"
                | "trait_definition"
                | "enum_definition"
        )
    };
    let enclosing: Vec<Node> = std::iter::successors(def.parent(), |n| n.parent())
        .filter(|&n| class_like(n))
        .collect();
    if lang == Lang::CSharp && enclosing.iter().any(|&c| modifiers(c).contains(&"partial")) {
        return false;
    }
    if private(def) {
        // (A Scala top-level definition's `private` is its package's.)
        return !(lang == Lang::Scala && enclosing.is_empty());
    }
    // (An override is reached through the class's public base, from any
    // file: `IOAsync.async_` of a `private[this] final class IOAsync
    // extends Async[IO]`.)
    if modifiers(def)
        .iter()
        .any(|m| matches!(*m, "override" | "@Override"))
    {
        return false;
    }
    // (Java, Scala and C# implement an abstract member with no `override`
    // said — a library base's, `IOAsync.pure` of cats' `Applicative`, out of
    // sight: a private class's members are its file's alone only where it
    // names no base.)
    let names_a_base = |class: Node| {
        let mut cursor = class.walk();
        class.children(&mut cursor).any(|c| {
            matches!(
                c.kind(),
                "extends_clause" | "superclass" | "super_interfaces" | "base_list"
            )
        })
    };
    enclosing.iter().enumerate().any(|(at, &class)| {
        private(class)
            && !(lang == Lang::Scala && at + 1 == enclosing.len())
            && (lang == Lang::Kotlin || !names_a_base(class))
    })
}

/// Whether the C++ function at `def` is one no C code can call (see
/// [`Located::cpp_only`]).
fn cpp_only(def: Node, lang: Lang) -> bool {
    if lang != Lang::Cpp {
        return false;
    }
    let (mut template, mut c_linkage, mut scoped) = (false, false, false);
    for n in std::iter::successors(def.parent(), |n| n.parent()) {
        match n.kind() {
            "template_declaration" => template = true,
            "linkage_specification" => c_linkage = true,
            "field_declaration_list" => scoped = true,
            "namespace_definition" if n.child_by_field_name("name").is_some() => scoped = true,
            _ => {}
        }
    }
    // Its name: qualified (`int test::fclose(FILE*)`, `Cart::add`), an
    // operator's or a destructor's.
    let mut at = Some(def);
    for _ in 0..16 {
        let Some(n) = at else { break };
        at = match n.kind() {
            "function_definition"
            | "declaration"
            | "field_declaration"
            | "pointer_declarator"
            | "attributed_declarator"
            | "function_declarator"
            | "parenthesized_declarator" => n.child_by_field_name("declarator"),
            // (Its declarator is no field of the grammar's: its last child.)
            "reference_declarator" => n
                .named_child_count()
                .checked_sub(1)
                .and_then(|last| u32::try_from(last).ok())
                .and_then(|last| n.named_child(last)),
            "qualified_identifier" | "operator_name" | "destructor_name" => {
                scoped = true;
                None
            }
            _ => None,
        };
    }
    template || (scoped && !c_linkage)
}

/// Whether the C++ function declarator `def` belongs to a statement inside
/// a function body. `std::string s(path);` builds a value, `emit
/// finished();` (a Qt signal) runs one, and a prototype written there only
/// names a function defined elsewhere: none is a function of the project,
/// and outlining them gave a call to `finished()` a definition to reach.
fn declared_in_a_body(def: Node, lang: Lang) -> bool {
    // (Not in a file read as C: a C++ header read so has its classes'
    // bodies taken for functions', their members' prototypes in them.)
    if lang != Lang::Cpp || def.kind() != "function_declarator" {
        return false;
    }
    std::iter::successors(def.parent(), |n| n.parent())
        .find(|n| !n.kind().ends_with("_declarator"))
        .filter(|n| n.kind() == "declaration")
        .and_then(|n| n.parent())
        .is_some_and(|p| p.kind() == "compound_statement")
}

/// Whether the C++ function declarator `def` is a conversion operator's
/// type the grammar took for a function's name: a macro before it
/// (`FMT_CONSTEXPR operator fmt::string_view() const`) leaves `operator` a
/// type and `string_view()` a declarator. A call to `string_view(…)` is
/// not one to it; nor is a conversion operator outlined where it parses.
fn conversion_operator(def: Node, lang: Lang, source: &str) -> bool {
    if lang != Lang::Cpp || def.kind() != "function_declarator" {
        return false;
    }
    let word = |c: char| c == '_' || c.is_alphanumeric();
    let mut before = source.get(..def.start_byte()).unwrap_or("").trim_end();
    // The type's path, when only its last name is the declarator's.
    while let Some(rest) = before.strip_suffix("::") {
        before = rest.trim_end_matches(word).trim_end();
    }
    before
        .strip_suffix("operator")
        .is_some_and(|rest| !rest.ends_with(word))
}

/// Where a definition is declared, to tell same-name definitions of
/// DIFFERENT owners apart (see [`Owner::same_as`]): overloads share an owner;
/// `A::draw` and `B::draw`, or the `run` entries of two object literals, do
/// not.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Owner {
    /// Byte span of the nearest enclosing body — a class, interface, enum or
    /// object-literal body, a namespace or function body, or the whole file.
    pub scope: (usize, usize),
    /// C++ only: the class or namespace the definition is a member of, when
    /// the syntax names it — the innermost qualifier of an out-of-class
    /// definition (`A` in `void ns::A::draw()`, template arguments dropped),
    /// or the class or namespace whose body holds the declaration. C++ lets
    /// one member be written in two places (declared in its class, defined
    /// after it), and only the name ties the two together; the scope alone
    /// would also call `A::draw` and `B::draw`, defined side by side, one
    /// owner's.
    pub member_of: Option<String>,
}

impl Owner {
    /// Whether two definitions belong to one owner: the same named class or
    /// namespace where the syntax names one for both, otherwise the same
    /// enclosing body. A named member and an unnamed one never match.
    pub fn same_as(&self, other: &Owner) -> bool {
        match (&self.member_of, &other.member_of) {
            (Some(a), Some(b)) => a == b,
            (None, None) => self.scope == other.scope,
            _ => false,
        }
    }
}

impl PartialEq for Located {
    fn eq(&self, other: &Self) -> bool {
        same_symbol(&self.symbol, &other.symbol)
            && self.declaration == other.declaration
            && self.signature_end == other.signature_end
            && self.cpp_public == other.cpp_public
            && self.decl_line == other.decl_line
            && self.body == other.body
            && self.container == other.container
            && self.owner == other.owner
            && self.accessed == other.accessed
            && self.internal == other.internal
    }
}

impl Eq for Located {}

impl Located {
    /// Whether this is a callable that exists only as a declaration.
    pub fn is_bodyless_callable(&self) -> bool {
        is_callable(&self.symbol.kind) && self.body.is_none()
    }

    /// This, found in a piece of a file, where it sits in the whole file:
    /// the piece starting `bytes` and `lines` into it.
    fn moved(mut self, bytes: usize, lines: usize) -> Located {
        self.symbol.line += lines;
        self.symbol.end_line += lines;
        self.declaration = (self.declaration.0 + bytes, self.declaration.1 + bytes);
        self.signature_end += bytes;
        self.decl_line += lines;
        self.body = self.body.map(|(first, last)| (first + lines, last + lines));
        self.owner.scope = (self.owner.scope.0 + bytes, self.owner.scope.1 + bytes);
        self
    }
}

/// Extract definition symbols from `source`. Returns an empty list when the
/// language has no tags query or parsing fails. Blocking; run off the UI thread.
pub fn extract(source: &str, lang_key: &str) -> Vec<Symbol> {
    extract_located(source, lang_key)
        .into_iter()
        .map(|l| l.symbol)
        .collect()
}

/// A Rust `impl` block as the outline heads the items in it: its first and
/// last lines, and what it implements — `Display for Point` for `impl
/// fmt::Display for Point`, `Stack<T>` for `impl<T> Stack<T>` (the row's
/// kind says `impl`). A method's name alone did not say whose it is: a
/// file's two `new`s read as one name twice, and `fmt` as nobody's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImplBlock {
    pub line: usize,
    pub end_line: usize,
    pub label: String,
    /// What the block is: `"implementation"` (Rust's `impl`) or
    /// `"instance"` (Haskell's `instance HasMeta Pandoc`).
    pub kind: &'static str,
}

/// The `impl` blocks of Rust `source`, in order: a module's, and those
/// inside a function or another block too.
pub fn rust_impl_blocks(source: &str) -> Vec<ImplBlock> {
    rust_impl_blocks_in(source, Lang::Rust)
}

/// [`rust_impl_blocks`] of a Rattle file, whose `impl` blocks are written
/// as Rust's are (one may be named, `impl Ord for Point as ByX`).
pub fn rattle_impl_blocks(source: &str) -> Vec<ImplBlock> {
    rust_impl_blocks_in(source, Lang::Rattle)
}

/// [`rust_impl_blocks`] of `source` read as `lang`: Rust, or Rattle.
pub fn rust_impl_blocks_in(source: &str, lang: Lang) -> Vec<ImplBlock> {
    let Some(tree) = crate::highlight::parse(source, lang) else {
        return Vec::new();
    };
    // Each name as the reader calls it in the file: `std::fmt::Display` is
    // `Display`, as a `use` brings it in (and a path ran the label past the
    // sidebar's edge).
    let text = |node: Node| -> Option<String> {
        let words: Vec<&str> = source.get(node.byte_range())?.split_whitespace().collect();
        Some(unqualified(&words.join(" ")))
    };
    let mut out = Vec::new();
    let mut cursor = tree.walk();
    'walk: loop {
        let node = cursor.node();
        if node.kind() == "impl_item"
            && let Some(ty) = node.child_by_field_name("type").and_then(text)
        {
            let negative = (0..node.child_count())
                .filter_map(|i| node.child(i as u32))
                .any(|c| c.kind() == "!");
            let label = match node.child_by_field_name("trait").and_then(text) {
                Some(t) if negative => format!("!{t} for {ty}"),
                Some(t) => format!("{t} for {ty}"),
                None => ty,
            };
            out.push(ImplBlock {
                line: node.start_position().row + 1,
                end_line: node.end_position().row + 1,
                label,
                kind: "implementation",
            });
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                break 'walk;
            }
        }
    }
    out
}

/// The `instance` declarations of Haskell `source`, in order, each labelled
/// by its head without its context: `HasMeta Pandoc` for `instance HasMeta
/// Pandoc where`, `FromJSON (Maybe a)` for `instance FromJSON a => FromJSON
/// (Maybe a)`. A file's instances define methods of one name each (two
/// `toJSON`s): the heading says whose each is.
pub fn haskell_instance_blocks(source: &str) -> Vec<ImplBlock> {
    let Some(tree) = crate::highlight::parse(source, Lang::Haskell) else {
        return Vec::new();
    };
    let words = |node: Node| -> Option<String> {
        let text = source.get(node.byte_range())?;
        Some(text.split_whitespace().collect::<Vec<_>>().join(" "))
    };
    let root = tree.root_node();
    let mut cursor = root.walk();
    let declarations = root
        .named_children(&mut cursor)
        .find(|n| n.kind() == "declarations");
    let Some(declarations) = declarations else {
        return Vec::new();
    };
    let mut cursor = declarations.walk();
    declarations
        .named_children(&mut cursor)
        .filter(|n| n.kind() == "instance")
        .filter_map(|n| {
            let class = n.child_by_field_name("name").and_then(words)?;
            let label = match n.child_by_field_name("patterns").and_then(words) {
                Some(types) => format!("{class} {types}"),
                None => class,
            };
            Some(ImplBlock {
                line: n.start_position().row + 1,
                end_line: n.end_position().row + 1,
                label,
                kind: "instance",
            })
        })
        .collect()
}

/// `text` with every path's qualifiers dropped: `std::fmt::Display` as
/// `Display`, `Vec<crate::Item>` as `Vec<Item>`.
fn unqualified(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        if c == ':' && chars.peek() == Some(&':') && !word.is_empty() {
            chars.next();
            word.clear();
            continue;
        }
        out.push_str(&word);
        word.clear();
        out.push(c);
    }
    out.push_str(&word);
    out
}

/// [`extract`] with the structural facts of [`Located`].
pub fn extract_located(source: &str, lang_key: &str) -> Vec<Located> {
    try_extract_located(source, lang_key).unwrap_or_default()
}

/// [`extract_located`], telling "this language has no outline" and "its query
/// is broken" apart from "this file declares nothing".
pub fn try_extract_located(source: &str, lang_key: &str) -> Result<Vec<Located>, QueryError> {
    let (lang, source) =
        crate::highlight::read_as(lang_key, source).ok_or(QueryError::Unsupported)?;
    let source = &*source;
    // Compile (or fetch) the query before parsing, so a language without an
    // outline costs nothing.
    if !lang.is_document() {
        crate::highlight::tags_query(lang)?;
    }
    if lang == Lang::Lean {
        return Ok(lean_located(source));
    }
    let Some(tree) = crate::highlight::parse(source, lang) else {
        return Ok(Vec::new());
    };
    Ok(located_in(&tree, source, lang))
}

/// The outline of an already-parsed file. `tree` must be `source` parsed with
/// `lang`'s grammar. A Lean file's is read one command at a time instead
/// (see [`crate::lean`]), the tree aside.
pub fn located_in(tree: &Tree, source: &str, lang: Lang) -> Vec<Located> {
    match lang {
        Lang::Lean => lean_located(source),
        Lang::Latex | Lang::Bibtex | Lang::Typst => {
            crate::passages::read(source, tree, lang).located(source)
        }
        Lang::Erlang | Lang::Haskell | Lang::Elixir => {
            merge_clauses(located_in_tree(tree, source, lang), source, lang)
        }
        Lang::C | Lang::Cpp => c_tests(located_in_tree(tree, source, lang), source),
        // One word half typed, or one `{{- if … }}`, and the grammar gives
        // the whole file up.
        Lang::Yaml if tree.root_node().has_error() => yaml_by_lines(source),
        _ => located_in_tree(tree, source, lang),
    }
}

/// The outline of a YAML file its grammar cannot read, from its lines.
fn yaml_by_lines(source: &str) -> Vec<Located> {
    crate::conftree::yaml_keys(source)
        .into_iter()
        .map(|key| Located {
            symbol: Symbol {
                name: key_name(key.name),
                kind: "field".into(),
                line: key.lines.0 + 1,
                end_line: key.lines.1 + 1,
            },
            signature_end: key.bytes.end,
            declaration: (key.bytes.start, key.bytes.end),
            cpp_public: None,
            decl_line: key.lines.0 + 1,
            body: None,
            container: None,
            owner: Owner {
                scope: (0, source.len()),
                member_of: None,
            },
            accessed: false,
            internal: false,
            cpp_only: false,
        })
        .collect()
}

/// A test's or a group's title as its runner says it: the string it is
/// named by, without its quotes — Scala's, Haskell's and Dart's tags take
/// the literal whole, and a JavaScript template string its backticks.
fn test_title(name: &str) -> &str {
    let name = name.trim();
    for quote in ["\"\"\"", "\"", "'", "`"] {
        if let Some(inner) = name
            .strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
        {
            return inner;
        }
    }
    name
}

/// The macros GoogleTest defines a test with (`TEST(Cart, Adds) { … }`):
/// to the grammar each is a function of that name.
const GTEST_MACROS: &[&str] = &["TEST", "TEST_F", "TEST_P"];

/// A C or C++ file's outline with its tests as tests, named as their
/// runner lists them ([`crate::langtests`]): GoogleTest's `TEST(Cart,
/// Adds)` was a function `TEST` (every test of a file one name), and
/// Catch2's and doctest's `TEST_CASE("adds")`, which the grammar reads as a
/// call and a block, was nothing at all — so neither held the calls made
/// in it.
fn c_tests(mut out: Vec<Located>, source: &str) -> Vec<Located> {
    let lines: Vec<&str> = source.lines().collect();
    let tests = crate::langtests::c_tests(&lines);
    if tests.is_empty() {
        return out;
    }
    // Where each line starts, for the byte span of a test the grammar
    // has no node for.
    let mut starts = Vec::with_capacity(lines.len() + 1);
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        starts.push(at);
        at += line.len();
    }
    starts.push(source.len());
    for test in tests {
        let (first, last) = test.span;
        if let Some(found) = out.iter_mut().find(|l| {
            l.symbol.line == test.line
                && l.symbol.kind == "function"
                && GTEST_MACROS.contains(&l.symbol.name.as_str())
        }) {
            found.symbol.name = test.name;
            found.symbol.kind = "test".into();
            continue;
        }
        if out
            .iter()
            .any(|l| l.symbol.line == test.line && l.symbol.kind == "test")
        {
            continue;
        }
        let from = starts.get(first - 1).copied().unwrap_or(0);
        let to = starts.get(last).copied().unwrap_or(source.len());
        out.push(Located {
            symbol: Symbol {
                name: test.name,
                kind: "test".into(),
                line: first,
                end_line: last,
            },
            declaration: (from, to),
            signature_end: starts.get(first).copied().unwrap_or(to),
            cpp_public: None,
            decl_line: first,
            body: Some((first, last)),
            container: None,
            owner: Owner {
                scope: (0, source.len()),
                member_of: None,
            },
            accessed: false,
            internal: false,
            cpp_only: false,
        });
    }
    out.sort_by_key(|l| (l.symbol.line, l.declaration.0));
    out
}

/// The argument a C macro that makes a function names it by (`test_stress`
/// in `TEST_BEGIN(test_stress) {`, read as a function `TEST_BEGIN` of one
/// parameter of the type `test_stress` and no name — which no function's
/// definition has): at the function's declarator, or its definition. Only
/// where the body follows the macro's call: `JEMALLOC_ATTR(malloc)
/// je_malloc(size_t size) {` is `je_malloc`, and a declaration in a body
/// (`T ret JEMALLOC_CC_SILENCE_INIT(NULL);`) is none.
pub(crate) fn c_macro_function_name(def: Node, source: &str) -> Option<String> {
    let (definition, declarator) = match def.kind() {
        "function_definition" => (def, def.child_by_field_name("declarator")?),
        _ => (def.parent()?, def),
    };
    if definition.kind() != "function_definition"
        || declarator.kind() != "function_declarator"
        || definition.child_by_field_name("declarator")? != declarator
    {
        return None;
    }
    let body = definition.child_by_field_name("body")?;
    if !source
        .get(declarator.end_byte()..body.start_byte())?
        .trim()
        .is_empty()
    {
        return None;
    }
    let name = source.get(declarator.child_by_field_name("declarator")?.byte_range())?;
    let capitals = name.len() > 2
        && name
            .bytes()
            .all(|c| c == b'_' || c.is_ascii_uppercase() || c.is_ascii_digit())
        && name.bytes().any(|c| c == b'_');
    if !capitals {
        return None;
    }
    let parameters = declarator.child_by_field_name("parameters")?;
    let mut cursor = parameters.walk();
    let params: Vec<Node> = parameters.named_children(&mut cursor).collect();
    let [param] = params.as_slice() else {
        return None;
    };
    if param.kind() != "parameter_declaration" || param.child_by_field_name("declarator").is_some()
    {
        return None;
    }
    let ty = param.child_by_field_name("type")?;
    (ty.kind() == "type_identifier").then(|| source.get(ty.byte_range()).map(str::to_string))?
}

/// The name of the Kotlin class (object) a member at `node` is in.
pub(crate) fn kotlin_class_of(node: Node, source: &str) -> Option<String> {
    let mut at = node.parent();
    while let Some(n) = at {
        if matches!(
            n.kind(),
            "class_declaration" | "object_declaration" | "companion_object"
        ) {
            return n
                .child_by_field_name("name")
                .and_then(|name| source.get(name.byte_range()))
                .map(str::to_string);
        }
        at = n.parent();
    }
    None
}

/// A function written as several clauses (Erlang) or equations (Haskell) —
/// each a definition of its own to the grammar — as ONE item: the first's
/// name and line, running to the last's end. An Erlang function is its name
/// AND its arity: `price/1` and `price/2` side by side are two.
fn merge_clauses(items: Vec<Located>, source: &str, lang: Lang) -> Vec<Located> {
    let arity = |item: &Located| match lang {
        Lang::Erlang => clause_arity(source, item),
        Lang::Elixir => elixir_arity(source, item),
        _ => None,
    };
    let mut out: Vec<Located> = Vec::with_capacity(items.len());
    for item in items {
        if let Some(prev) = out.last_mut()
            && matches!(prev.symbol.kind.as_str(), "function" | "macro")
            && item.symbol.kind == prev.symbol.kind
            && prev.symbol.name == item.symbol.name
            && arity(prev) == arity(&item)
        {
            prev.symbol.end_line = prev.symbol.end_line.max(item.symbol.end_line);
            prev.declaration.1 = prev.declaration.1.max(item.declaration.1);
            prev.body = match (prev.body, item.body) {
                (Some((first, _)), Some((_, last))) => Some((first, last)),
                (body, None) | (None, body) => body,
            };
            continue;
        }
        out.push(item);
    }
    out
}

/// How many arguments an Erlang clause's head takes — its name's
/// parenthesized list (`price(A, B)`: 2).
pub(crate) fn clause_arity(source: &str, item: &Located) -> Option<usize> {
    let text = source.get(item.declaration.0..item.declaration.1)?;
    // From the clause's own name: a `-spec` or a comment before it says
    // nothing of its head.
    let at = head_of(text, &item.symbol.name, &[""])?;
    Some(head_arguments(&text[at..], true)?.0)
}

/// An Elixir clause's arity: its head's arguments (`def f(a, b)` two, a
/// bare `def f` none), read from the name on — never from its body, whose
/// calls have parentheses of their own, nor from a `@doc` before it.
pub(crate) fn elixir_arity(source: &str, item: &Located) -> Option<usize> {
    let text = source.get(item.declaration.0..item.declaration.1)?;
    let at = head_of(text, &item.symbol.name, ELIXIR_DEFINES)?;
    Some(head_arguments(&text[at..], false).map_or(0, |(n, _)| n))
}

/// How many of an Elixir clause's arguments have a default (`b \\ 1`): a
/// call may leave each out, so `def f(a, b \\ 1)` is `f/1` and `f/2`.
pub(crate) fn elixir_defaults(source: &str, item: &Located) -> usize {
    let Some(text) = source.get(item.declaration.0..item.declaration.1) else {
        return 0;
    };
    head_of(text, &item.symbol.name, ELIXIR_DEFINES)
        .and_then(|at| head_arguments(&text[at..], false))
        .map_or(0, |(_, defaults)| defaults)
}

/// The keywords an Elixir function or macro is defined by.
const ELIXIR_DEFINES: &[&str] = &[
    "def",
    "defp",
    "defmacro",
    "defmacrop",
    "defguard",
    "defguardp",
    "defdelegate",
    "defn",
    "defnp",
];

/// Where in `text` the head of the definition of `name` starts: `name`
/// right after one of `keywords` (an Elixir `def`), or at a line's start
/// (an Erlang clause, `keywords` `[""]`) — and followed by its arguments'
/// parenthesis or by none.
fn head_of(text: &str, name: &str, keywords: &[&str]) -> Option<usize> {
    let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '?' | '!');
    let mut from = 0;
    while let Some(i) = text[from..].find(name) {
        let at = from + i;
        from = at + name.len().max(1);
        let after = &text[at + name.len()..];
        if after.starts_with(is_name) {
            continue;
        }
        let before = &text[..at];
        let line = &before[before.rfind('\n').map_or(0, |i| i + 1)..];
        let defined = keywords.iter().any(|k| {
            if k.is_empty() {
                line.trim().is_empty()
            } else {
                line.trim_end().strip_suffix(k).is_some_and(|rest| {
                    rest.trim().is_empty() && line.len() > line.trim_end().len()
                })
            }
        });
        if defined {
            return Some(at + name.len());
        }
    }
    None
}

/// The arguments of the head starting at `text` (just past the name): how
/// many, and how many have an Elixir default — counted at the top level of
/// the parenthesis, past brackets, binaries (`<<A:8, B/binary>>`), strings
/// and character literals. `None` when no parenthesis follows.
fn head_arguments(text: &str, erlang: bool) -> Option<(usize, usize)> {
    let rest = text.strip_prefix('(')?;
    let bytes = rest.as_bytes();
    let (mut depth, mut args, mut defaults) = (0usize, 0usize, 0usize);
    let (mut empty, mut defaulted) = (true, false);
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match c {
            b'"' | b'\'' => {
                // A string (a charlist, a quoted atom): to its close.
                i += 1;
                while i < bytes.len() && bytes[i] != c {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                empty = false;
            }
            // Erlang's character literal: `$,` is no comma.
            b'$' => {
                i += 1;
                empty = false;
            }
            b'<' if bytes.get(i + 1) == Some(&b'<') => {
                depth += 1;
                i += 1;
                empty = false;
            }
            // An anonymous function (Elixir's `fn a, b -> a end` in a
            // default, Erlang's `fun (A) -> A end`): its commas are its own.
            // Elixir's `fun` is a name like any (`{mod, fun}`), and so is an
            // Erlang `fun` not opening one (`fun f/1`).
            b'f' | b'e'
                if !(i > 0 && (bytes[i - 1] == b'_' || bytes[i - 1].is_ascii_alphanumeric())) =>
            {
                let word_end = rest[i..]
                    .find(|c: char| !(c == '_' || c.is_ascii_alphanumeric()))
                    .map_or(bytes.len(), |n| i + n);
                let opens = match &rest[i..word_end] {
                    "fn" => !erlang,
                    "fun" => erlang && rest[word_end..].trim_start().starts_with('('),
                    _ => false,
                };
                if opens {
                    depth += 1;
                } else if &rest[i..word_end] == "end" {
                    depth = depth.saturating_sub(1);
                }
                i = word_end;
                empty = false;
                continue;
            }
            b'>' if bytes.get(i + 1) == Some(&b'>') && depth > 0 => {
                depth -= 1;
                i += 1;
            }
            b'(' | b'[' | b'{' => {
                depth += 1;
                empty = false;
            }
            b')' | b']' | b'}' if depth == 0 => break,
            b')' | b']' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                args += 1;
                defaults += usize::from(defaulted);
                defaulted = false;
            }
            b'\\' if depth == 0 && bytes.get(i + 1) == Some(&b'\\') => {
                defaulted = true;
                i += 1;
            }
            c if !c.is_ascii_whitespace() => empty = false,
            _ => {}
        }
        i += 1;
    }
    if empty {
        return Some((0, 0));
    }
    Some((args + 1, defaults + usize::from(defaulted)))
}

/// A Lean file's outline: each command parsed on its own
/// ([`crate::lean::commands`]), so a command the grammar cannot read costs
/// that command's declarations and no other's, and its positions moved to
/// where the command sits in the file.
fn lean_located(source: &str) -> Vec<Located> {
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&Lang::Lean.grammar()).is_err() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut lines_before = 0;
    let mut counted_to = 0;
    let commands = crate::lean::commands(source);
    let (_, ends) = crate::lean::scopes(source, &commands);
    // Each command's first line, and the outline entry of each namespace
    // by its command: a namespace spans to its `end`, its declarations
    // nested in it — one line long, it held nothing.
    let mut first_lines = Vec::with_capacity(commands.len());
    let mut namespaces: Vec<(usize, usize)> = Vec::new();
    for (index, range) in commands.iter().cloned().enumerate() {
        lines_before += source[counted_to..range.start].matches('\n').count();
        counted_to = range.start;
        first_lines.push(lines_before + 1);
        let original = &source[range.clone()];
        let command = crate::lean::readable(original);
        let Some(tree) = parser.parse(command.as_bytes(), None) else {
            continue;
        };
        let mut found = located_in_tree(&tree, &command, Lang::Lean);
        // What the command's first line declares, read from its text: the
        // grammar half-reads many a declaration (`instance A.b` names `b`
        // alone; a `↦` it does not know loses the whole), and an outline
        // that misses one at the start of a line misleads.
        if let Some(head) = crate::lean::head(original) {
            let line = original[..head.keyword].matches('\n').count() + 1;
            let name = &original[head.name.clone()];
            let main = found.iter_mut().find(|l| {
                l.symbol.line == line && !matches!(l.symbol.kind.as_str(), "field" | "constructor")
            });
            let at = match main {
                Some(l) => {
                    // The name is the one the text writes, whatever part of
                    // it the grammar read: the last part of a dotted name
                    // (`b` of `instance A.b`), its first (`NeZero` of
                    // `instance NeZero.one`, the rest an error), the part
                    // before a subscript (`Group` of `Group₁`), its
                    // universe parameters' dot (`div.inductionOn.` of
                    // `.{u}`), or, for a name of letters it does not know
                    // (`def 𝒪 : Sheaf …`), its type's (`Sheaf`). Only a
                    // name ending the grammar's was taken, and the outline
                    // listed `NeZero.one` as `NeZero`, and three structures
                    // `Group₁`, `Group₂`, `Group₁Cat` all as `Group`.
                    if l.symbol.name != name {
                        l.symbol.name = name.to_string();
                    }
                    found
                        .iter()
                        .position(|l| l.symbol.line == line && l.symbol.name == name)
                }
                None => {
                    found.insert(0, lean_head_located(original, &head, line));
                    Some(0)
                }
            };
            // The declaration is its whole command: its `where` helpers and
            // its `termination_by` too — the grammar's node ended at its
            // body's first line, and an Explain of it lacked its helpers.
            if let Some(at) = at {
                let text = original.trim_end();
                let last = (text.matches('\n').count() + 1).max(line);
                let l = &mut found[at];
                if last > l.symbol.end_line
                    && !matches!(head.kind, "struct" | "class" | "inductive")
                {
                    l.symbol.end_line = last;
                    l.declaration.1 = l.declaration.1.max(text.len());
                    if let Some(body) = l.body.as_mut() {
                        body.1 = last;
                    }
                }
                if matches!(head.kind, "function" | "theorem") {
                    found.extend(lean_where_helpers(original, line));
                }
                if matches!(head.kind, "struct" | "class") {
                    lean_fields(original, line, &mut found);
                }
            }
        }
        if ends.contains_key(&index)
            && let Some(at) = found.iter().position(|l| l.symbol.kind == "module")
        {
            namespaces.push((index, out.len() + at));
        }
        out.extend(
            found
                .into_iter()
                .map(|l| l.moved(range.start, lines_before)),
        );
    }
    for (index, at) in namespaces {
        // To its `end`'s line, or the file's end where it has none.
        let (end_line, end_byte) = match ends.get(&index).copied().flatten() {
            Some(end) => {
                let range = &commands[end];
                let text = source[range.clone()].trim_end();
                (first_lines[end], range.start + text.len())
            }
            None => (source.lines().count().max(1), source.trim_end().len()),
        };
        let l = &mut out[at];
        if end_line > l.symbol.line {
            l.symbol.end_line = end_line;
            l.declaration.1 = l.declaration.1.max(end_byte);
            l.body = Some((l.symbol.line, end_line));
        }
    }
    out
}

/// Each Lean declaration's namespace, by its 1-based line: what it is
/// called by from outside it (`Clew.Extracted.Voice` for `toModel`
/// declared in `namespace Voice` in `namespace Clew.Extracted`). Not the
/// declarations at the top, which are in none.
pub(crate) fn lean_owners(
    source: &str,
    symbols: &[Located],
) -> std::collections::HashMap<usize, String> {
    let commands = crate::lean::commands(source);
    let (paths, _) = crate::lean::scopes(source, &commands);
    // Each command's first line, in order, to find the one a line is in.
    let mut firsts = Vec::with_capacity(commands.len());
    let mut line = 1;
    let mut counted_to = 0;
    for range in &commands {
        line += source[counted_to..range.start].matches('\n').count();
        counted_to = range.start;
        firsts.push(line);
    }
    symbols
        .iter()
        .filter_map(|l| {
            let at = firsts
                .partition_point(|&first| first <= l.symbol.line)
                .checked_sub(1)?;
            let path = paths.get(at).filter(|p| !p.is_empty())?;
            Some((l.symbol.line, path.clone()))
        })
        .collect()
}

/// The helpers a Lean declaration defines in its `where` clause (`go` in
/// `def f … := go n where go …`), each from its line to the next one's, as
/// functions of their own: they were in no outline. `line` is the
/// declaration's first line in `command`.
fn lean_where_helpers(command: &str, line: usize) -> Vec<Located> {
    let lines: Vec<&str> = command.lines().collect();
    // The `where` on a line of its own, or ending one.
    let Some(at) = lines.iter().enumerate().skip(line - 1).find_map(|(i, l)| {
        let code = l.split("--").next().unwrap_or("").trim_end();
        (code.trim() == "where" || code.ends_with(" where")).then_some(i)
    }) else {
        return Vec::new();
    };
    let indent_of = |l: &str| l.len() - l.trim_start().len();
    let mut helpers: Vec<(usize, &str)> = Vec::new();
    let mut indent = None;
    // Inside a helper's doc comment, over lines: its words name nothing.
    let mut in_comment = false;
    for (i, l) in lines.iter().enumerate().skip(at + 1) {
        let t = l.trim();
        if in_comment {
            in_comment = !t.contains("-/");
            continue;
        }
        if let Some(rest) = t.strip_prefix("/-") {
            in_comment = !rest.contains("-/");
            continue;
        }
        if t.is_empty() || t.starts_with("--") {
            continue;
        }
        let here = indent_of(l);
        if t.starts_with("termination_by") || t.starts_with("decreasing_by") {
            if here <= indent.unwrap_or(usize::MAX) {
                break;
            }
            continue;
        }
        let at_indent = *indent.get_or_insert(here);
        if here < at_indent {
            break;
        }
        if here > at_indent {
            continue;
        }
        let t = t.trim_start_matches("@[").trim_start();
        let len = crate::lean::name_len(t);
        let name = &t[..len];
        let follows = t[len..].trim_start();
        let defines = name.chars().next().is_some_and(crate::lean::starts_name)
            && (follows.starts_with(':') && !follows.starts_with(":=")
                || follows.starts_with('(')
                || follows.starts_with('{')
                || follows.starts_with('[')
                || follows.is_empty());
        if defines && name != "|" {
            helpers.push((i, name));
        }
    }
    let starts: Vec<usize> = helpers.iter().map(|(i, _)| *i).collect();
    let offset_of = |i: usize| -> usize { lines[..i].iter().map(|l| l.len() + 1).sum() };
    helpers
        .iter()
        .enumerate()
        .map(|(n, &(i, name))| {
            let last = starts
                .get(n + 1)
                .map_or_else(|| lines.len(), |&next| next)
                .max(i + 1);
            // Its own lines, past those it ends before (a blank, a comment).
            let last = (i + 1..=last)
                .rev()
                .find(|&k| lines.get(k - 1).is_some_and(|l| !l.trim().is_empty()))
                .unwrap_or(i + 1);
            let start = offset_of(i);
            let end = (offset_of(last - 1) + lines[last - 1].len()).min(command.len());
            Located {
                symbol: Symbol {
                    name: name.to_string(),
                    kind: "function".to_string(),
                    line: i + 1,
                    end_line: last,
                },
                declaration: (start, end),
                // At its `:=`, as a declaration's statement ends; its line's
                // end where its equations are below it.
                signature_end: start + lines[i].find(":=").unwrap_or(lines[i].len()),
                cpp_public: None,
                decl_line: i + 1,
                body: Some((i + 1, last)),
                container: None,
                owner: Owner {
                    scope: (0, command.len()),
                    member_of: None,
                },
                accessed: false,
                internal: false,
                cpp_only: false,
            }
        })
        .collect()
}

/// A Lean structure's fields as its text writes them, set right in `found`
/// (the command's entries; `line` its first line): a custom constructor
/// (`mk ::`) is the constructor, not a field, and the field below it is
/// one; each name of `x y : Nat` is a field. The grammar listed `mk` as a
/// field, lost the field after it, and only the last of several names.
fn lean_fields(command: &str, line: usize, found: &mut Vec<Located>) {
    let lines: Vec<&str> = command.lines().collect();
    let Some(at) = lines.iter().enumerate().skip(line - 1).find_map(|(i, l)| {
        let code = l.split("--").next().unwrap_or("").trim_end();
        (code.trim() == "where" || code.ends_with(" where")).then_some(i)
    }) else {
        return;
    };
    let indent_of = |l: &str| l.len() - l.trim_start().len();
    let mut indent = None;
    let mut offset: usize = lines[..=at].iter().map(|l| l.len() + 1).sum();
    // Inside a field's doc comment, over lines: its words are no fields.
    let mut in_comment = false;
    for (i, l) in lines.iter().enumerate().skip(at + 1) {
        let start = offset;
        offset += l.len() + 1;
        let t = l.trim();
        if in_comment {
            in_comment = !t.contains("-/");
            continue;
        }
        if let Some(rest) = t.strip_prefix("/-") {
            in_comment = !rest.contains("-/");
            continue;
        }
        if t.is_empty() || t.starts_with("--") || t.starts_with('|') {
            continue;
        }
        let here = indent_of(l);
        if here == 0 {
            break;
        }
        if here != *indent.get_or_insert(here) {
            continue;
        }
        let line_no = i + 1;
        let entry = |name: &str, kind: &str, from: usize| Located {
            symbol: Symbol {
                name: name.to_string(),
                kind: kind.to_string(),
                line: line_no,
                end_line: line_no,
            },
            declaration: (from, start + l.len()),
            signature_end: start + l.len(),
            cpp_public: None,
            decl_line: line_no,
            body: None,
            container: None,
            owner: Owner {
                scope: (0, command.len()),
                member_of: None,
            },
            accessed: false,
            internal: false,
            cpp_only: false,
        };
        // `mk ::`: the constructor.
        if let Some(name) = t.strip_suffix("::").map(str::trim)
            && !name.is_empty()
            && crate::lean::name_len(name) == name.len()
        {
            match found
                .iter_mut()
                .find(|f| f.symbol.line == line_no && f.symbol.name == name)
            {
                Some(f) => f.symbol.kind = "constructor".to_string(),
                None => found.push(entry(name, "constructor", start + here)),
            }
            continue;
        }
        // The names before the field's type (or its binders): a field has
        // one, or a default given to an inherited field (`x := 1`), which
        // is none.
        let Some(head_end) = t.find([':', '(', '{', '[']) else {
            continue;
        };
        if t[head_end..].starts_with(":=") || !t.contains(':') {
            continue;
        }
        let names: Vec<&str> = t[..head_end].split_whitespace().collect();
        if names.is_empty() || names.iter().any(|n| crate::lean::name_len(n) != n.len()) {
            continue;
        }
        for name in names {
            let known = found
                .iter()
                .any(|f| f.symbol.line == line_no && f.symbol.name == name);
            if !known {
                let from = start + l.find(name).unwrap_or(here);
                found.push(entry(name, "field", from));
            }
        }
    }
}

/// The outline entry of a Lean declaration the grammar could not read, from
/// what its text says ([`crate::lean::head`]); `line` is its keyword's.
fn lean_head_located(command: &str, head: &crate::lean::Head, line: usize) -> Located {
    let end = command.trim_end().len();
    let last = (command[..end].matches('\n').count() + 1).max(line);
    Located {
        symbol: Symbol {
            name: command[head.name.clone()].to_string(),
            kind: head.kind.to_string(),
            line,
            end_line: last,
        },
        declaration: (0, end),
        signature_end: head.signature_end,
        cpp_public: None,
        decl_line: 1,
        body: (head.kind != "axiom").then_some((line, last)),
        container: None,
        owner: Owner {
            scope: (0, command.len()),
            member_of: None,
        },
        accessed: false,
        internal: false,
        cpp_only: false,
    }
}

/// Whether `def`, which the C or C++ tags take for a type's definition,
/// only names again a type defined elsewhere — or right there:
///
/// - `enum Color color;`, `union Value v;`: a field or a variable of the
///   type, which has no body here. The grammars' own tags take any `enum`
///   specifier, and any declaration of a union's, for a definition: a
///   struct with a field of an enum held a type of the enum's name, and
///   the project two types called `Color`.
/// - `typedef struct Line { … } Line;`: the struct, and a typedef of its
///   own name around it. One type to C, it was listed twice, the struct
///   inside the typedef — and a name two types answer to draws no arrow on
///   the Type Graph, so the commonest way to declare a C type drew none.
///   The struct is the one kept: it has the fields.
fn names_a_c_type_again(def: Node, name: &str, source: &str) -> bool {
    let specifier = |n: Node| {
        matches!(
            n.kind(),
            "struct_specifier" | "union_specifier" | "enum_specifier" | "class_specifier"
        )
    };
    match def.kind() {
        "enum_specifier" => def.child_by_field_name("body").is_none(),
        // A union's declaration: one with a body is the union's own
        // definition, tagged as a struct's is (`C_TYPE_TAGS`).
        "declaration" => def
            .child_by_field_name("type")
            .is_some_and(|ty| ty.kind() == "union_specifier"),
        "type_definition" => def.child_by_field_name("type").is_some_and(|ty| {
            specifier(ty)
                && ty.child_by_field_name("body").is_some()
                && ty
                    .child_by_field_name("name")
                    .and_then(|n| source.get(n.byte_range()))
                    == Some(name)
        }),
        _ => false,
    }
}

/// The outline of `tree`, `source` parsed with `lang`'s grammar whole.
fn located_in_tree(tree: &Tree, source: &str, lang: Lang) -> Vec<Located> {
    let Ok(query) = crate::highlight::tags_query(lang) else {
        return Vec::new();
    };
    let capture_names = query.capture_names();
    let mut cursor = QueryCursor::new();
    let mut out: Vec<Located> = Vec::new();
    let cpp_access = if lang == Lang::Cpp {
        cpp_member_access(tree, source)
    } else {
        HashMap::new()
    };
    // No match starts deeper than a real definition sits: the cursor keeps
    // a state per enclosing pattern in progress, which cost depth² over a
    // deeply nested file, and everything below climbs from the definition
    // through its parents — each found by tree-sitter walking down from the
    // root.
    cursor.set_max_start_depth(Some(MAX_DEF_DEPTH));
    // Python's functions, by their index in `out`: the scope each is
    // declared in, and whether it is an `@overload` stub.
    let mut overloads: Vec<(usize, usize, bool)> = Vec::new();
    // JavaScript's and TypeScript's functions and classes: where each is
    // written, and whether what names it here says nothing of it.
    let ecma = matches!(lang, Lang::JavaScript | Lang::TypeScript | Lang::Tsx);
    let mut named: Vec<Named> = Vec::new();
    let mut matches = cursor.matches(query, tree.root_node(), source.as_bytes());
    while let Some(m) = matches.next() {
        let mut kind: Option<&str> = None;
        let mut name: Option<&str> = None;
        let mut name_at = 0;
        let mut name_node: Option<Node> = None;
        let mut def: Option<Node> = None;
        for capture in m.captures {
            let capture_name = capture_names[capture.index as usize];
            if let Some(k) = capture_name.strip_prefix("definition.") {
                kind = Some(k);
                def = Some(capture.node);
            } else if capture_name == "name" {
                name = source.get(capture.node.byte_range()).or(name);
                name_at = capture.node.start_byte();
                name_node = Some(capture.node);
            }
        }
        let (Some(kind), Some(name), Some(def)) = (kind, name, def) else {
            continue;
        };
        // The part of a statement that gives the name, and what of the
        // statement declares it.
        let part = name_node.filter(|_| ecma).and_then(|n| ecma_part(def, n));
        let def = part.map_or(def, |part| ecma_declaration(def, part));
        if declared_in_a_body(def, lang) || conversion_operator(def, lang, source) {
            continue;
        }
        if matches!(lang, Lang::C | Lang::Cpp) && names_a_c_type_again(def, name, source) {
            continue;
        }
        let name: std::borrow::Cow<str> = match lang {
            Lang::Lean => lean_name(def, source).unwrap_or(name).into(),
            Lang::Sql => crate::apidoc::unquote_sql(name).into(),
            // (A namespace by its whole path: its pattern names the first
            // part of it.)
            Lang::Blood if def.kind() == "namespace_item" => {
                crate::blood::namespace_name(def, source).into()
            }
            // (And an `impl` by what it gives to what.)
            Lang::Blood if def.kind() == "impl_item" => {
                match crate::blood::impl_name(def, source) {
                    Some(name) => name.into(),
                    None => continue,
                }
            }
            // (A test by its title as Blood reads it, escapes and all.)
            Lang::Blood if def.kind() == "test_item" => match crate::blood::test_title(name) {
                Some(title) if !title.is_empty() => title.into(),
                _ => continue,
            },
            // (What a path names, `struct std.rand.Rng`, by the path's
            // last word: its pattern names the first.)
            Lang::Blood => match crate::blood::last_name(def, source) {
                Some((last, at)) => {
                    name_at = at;
                    last.into()
                }
                None => name.into(),
            },
            Lang::Css | Lang::Scss | Lang::Less => stylesheet_name(kind, name).into(),
            // (What its pattern names is the tag.)
            Lang::Html if kind == "section" => {
                let heading = source.get(def.byte_range()).unwrap_or_default();
                match heading_words(heading) {
                    Some(words) => words.into(),
                    None => continue,
                }
            }
            Lang::Html => format!("#{}", name.trim()).into(),
            // (What another's keys are taken in by is no key of its own.)
            Lang::Yaml if name == "<<" => continue,
            Lang::Json | Lang::Yaml if beside_its_holder(def) => continue,
            Lang::Toml if def.kind() == "table_array_element" => {
                list_item_name(def, name, source).into()
            }
            Lang::Yaml | Lang::Toml => key_name(name).into(),
            _ if matches!(kind, "test" | "suite") => test_title(name).into(),
            _ => name.into(),
        };
        // A destructor a C++ header read as C names by its class's name
        // alone (`~basic_memory_buffer()`): never what a call of the class
        // (a constructor) runs.
        let name: std::borrow::Cow<str> = if matches!(lang, Lang::C | Lang::Cpp | Lang::CSharp)
            && source
                .get(..name_at)
                .is_some_and(|b| b.trim_end().ends_with('~'))
        {
            format!("~{name}").into()
        } else {
            name
        };
        // A C function a macro makes after another's end (`TEST_END` /
        // `TEST_BEGIN(test_stress) {`, read as `TEST_BEGIN` of one
        // parameter of no name): named by the macro's argument.
        let name: std::borrow::Cow<str> = match matches!(lang, Lang::C | Lang::Cpp)
            .then(|| c_macro_function_name(def, source))
            .flatten()
        {
            Some(argument) => argument.into(),
            None => name,
        };
        // A C# operator (`operator +`, a conversion's `operator string`),
        // and a Kotlin constructor or `init` block — its class's, by the
        // class's name, as a call of the class (`Reader(5)`) runs it.
        let name: std::borrow::Cow<str> = match lang {
            Lang::CSharp
                if matches!(
                    def.kind(),
                    "operator_declaration" | "conversion_operator_declaration"
                ) =>
            {
                format!("operator {name}").into()
            }
            Lang::Kotlin
                if matches!(
                    def.kind(),
                    "secondary_constructor" | "anonymous_initializer"
                ) =>
            {
                match kotlin_class_of(def, source) {
                    Some(class) => class.into(),
                    None => continue,
                }
            }
            _ => name,
        };
        let name = &*name;
        // A Dart named constructor (`factory Temperature.fromJson(…)`) is
        // its second name's: `Temperature(…)` never calls it.
        if lang == Lang::Dart
            && source
                .get(name_at + name.len()..)
                .and_then(|rest| rest.strip_prefix('.'))
                .is_some_and(|rest| rest.starts_with(|c: char| c == '_' || c.is_alphabetic()))
        {
            continue;
        }
        // (A Blood declaration holds its attributes: it is at the line
        // its own words begin on, after them.)
        let line = match lang {
            Lang::Blood => crate::blood::declared_line(def),
            _ => def.start_position().row + 1,
        };
        let (decl_line, body) = shape_of(def, lang);
        let (declaration, signature_end, declaration_line) = declaration_bytes(def, lang, source);
        // The whole definition's last line. For C/C++ the tag is the
        // `function_declarator` (`foo(int x)`), and for Dart the signature:
        // neither node reaches the body, so `end_line` stopped at the `)` and
        // a caret anywhere in the body was "in no function" to every lookup
        // that asks which symbol spans a line. The body span says where it
        // really ends.
        let end_line = match lang {
            Lang::Yaml | Lang::Toml => last_line_of_key(def, source),
            _ => body
                .map_or(0, |(_, last)| last)
                .max(def.end_position().row + 1)
                .max(line),
        };
        if lang == Lang::Python && kind == "function" {
            let (scope, stub) = python_overload(def, source);
            overloads.push((out.len(), scope, stub));
        }
        let kind = match part {
            Some(part) if kind == "constant" => ecma_binding_kind(part, source),
            // `export default cache = new Map()`.
            None if ecma && kind == "constant" => "variable",
            _ => refine_kind(def, kind, lang, name, source),
        };
        if ecma
            && matches!(kind, "function" | "method" | "class")
            && let Some(value) = ecma_value(part.unwrap_or(def), source)
        {
            named.push(Named {
                entry: out.len(),
                value: value.start_byte(),
                by_exports: value.child_by_field_name("name").is_some()
                    && names_the_module(def, source),
            });
        }
        out.push(Located {
            symbol: Symbol {
                name: name.to_string(),
                kind: kind.to_string(),
                line,
                end_line,
            },
            decl_line: decl_line.min(declaration_line).min(line),
            declaration,
            signature_end,
            cpp_public: member_access(def, &cpp_access),
            body,
            container: container_of(def, lang),
            owner: owner_of(def, source, lang),
            accessed: (lang == Lang::Python && python_property(def, source))
                || (lang == Lang::Swift && crate::swift::computed(def)),
            internal: file_local(def, lang, source),
            cpp_only: cpp_only(def, lang),
        });
    }
    drop_overload_stubs(&mut out, &overloads);
    drop_named_again(&mut out, &named);
    // In the order they are written in, several on one line too: a type
    // before what is in it. Stable, so of two patterns naming the same symbol
    // the first match wins (e.g. the Rust method pattern over the plain
    // function one).
    out.sort_by(|a, b| {
        let written = |l: &Located| (l.symbol.line, l.declaration.0);
        written(a)
            .cmp(&written(b))
            .then_with(|| a.symbol.name.cmp(&b.symbol.name))
    });
    out.dedup_by(|a, b| {
        a.symbol.line == b.symbol.line
            && a.symbol.name == b.symbol.name
            && a.declaration == b.declaration
    });
    out
}

/// Exact declaration and signature bounds for Docs. Tags sometimes name only
/// a declarator, while an export/template wrapper supplies its modifiers.
fn declaration_bytes(def: Node, lang: Lang, source: &str) -> ((usize, usize), usize, usize) {
    let mut declaration = def;
    if matches!(lang, Lang::C | Lang::Cpp) && def.kind() == "function_declarator" {
        while let Some(parent) = declaration.parent() {
            match parent.kind() {
                "pointer_declarator"
                | "reference_declarator"
                | "parenthesized_declarator"
                | "attributed_declarator"
                | "function_declarator" => declaration = parent,
                "function_definition" | "declaration" | "field_declaration" => {
                    declaration = parent;
                    break;
                }
                _ => break,
            }
        }
    }
    if lang == Lang::Dart
        && let Some(parent) = declaration
            .parent()
            .filter(|p| p.kind() == "method_signature")
    {
        declaration = parent;
    }
    let mut body = declaration.child_by_field_name("body");
    // A Swift computed property's or subscript's accessors.
    if lang == Lang::Swift && body.is_none() {
        body = declaration
            .child_by_field_name("computed_value")
            .or_else(|| {
                let mut cursor = declaration.walk();
                declaration
                    .named_children(&mut cursor)
                    .find(|c| c.kind() == "computed_property")
            });
    }
    // Function-valued bindings and fields hold their body in a value node.
    if body.is_none() {
        let mut cursor = declaration.walk();
        for child in declaration.named_children(&mut cursor) {
            let value = child.child_by_field_name("value").unwrap_or(child);
            if matches!(value.kind(), "arrow_function" | "function_expression") {
                body = value.child_by_field_name("body");
                break;
            }
        }
        if body.is_none() {
            body = declaration
                .child_by_field_name("value")
                .or_else(|| declaration.child_by_field_name("right"))
                .filter(|v| matches!(v.kind(), "arrow_function" | "function_expression"))
                .and_then(|v| v.child_by_field_name("body"));
        }
    }
    // (And through a wrapper, or what else it is assigned to.)
    if body.is_none() && matches!(lang, Lang::JavaScript | Lang::TypeScript | Lang::Tsx) {
        let mut cursor = declaration.walk();
        let part = match declaration.kind() {
            "lexical_declaration" | "variable_declaration" => declaration
                .named_children(&mut cursor)
                .find(|n| n.kind() == "variable_declarator"),
            _ => Some(declaration),
        };
        body = part
            .and_then(|part| ecma_value(part, source))
            .and_then(|value| value.child_by_field_name("body"));
    }
    if lang == Lang::Dart {
        body = body.or_else(|| {
            declaration
                .next_named_sibling()
                .filter(|n| n.kind() == "function_body")
        });
        // A mixin's body is a child of no field name: its signature ran on
        // through every member it has.
        if body.is_none() && declaration.kind() == "mixin_declaration" {
            let mut cursor = declaration.walk();
            body = declaration
                .named_children(&mut cursor)
                .find(|c| c.kind() == "class_body");
        }
    }
    // A Lua function bound by `local f = function`: its statement whole;
    // one a name or a field holds, its function's body.
    if lang == Lang::Lua {
        (declaration, body) = crate::lua::declaration_and_body(declaration);
    }
    let end = body.map_or(declaration.end_byte(), |b| {
        b.end_byte().max(declaration.end_byte())
    });
    let signature_end = body
        // Tuple fields are part of a tuple struct's signature, and the value
        // of an expression-bodied arrow is not a braced implementation.
        .filter(|b| {
            b.kind() != "ordered_field_declaration_list"
                && (!matches!(lang, Lang::JavaScript | Lang::TypeScript | Lang::Tsx)
                    || matches!(
                        b.kind(),
                        "statement_block" | "class_body" | "interface_body" | "enum_body"
                    ))
        })
        .map_or(declaration.end_byte(), |b| b.start_byte());
    // A `macro_rules!` has no body field: its rules are its signature's
    // tail, and the signature was the whole macro on one line (3,000
    // characters for serde's helpers). It is `macro_rules! name`.
    let signature_end = match (lang, def.kind()) {
        (Lang::Rust | Lang::Rattle, "macro_definition") => def
            .child_by_field_name("name")
            .map_or(signature_end, |n| n.end_byte()),
        _ => signature_end,
    };
    let mut top = template_wrapper(declaration);
    if let Some(export) = top.parent().filter(|p| p.kind() == "export_statement") {
        top = export;
    } else if matches!(lang, Lang::JavaScript | Lang::TypeScript | Lang::Tsx)
        && top.parent().is_some_and(|p| p.kind() == "program")
        && let Some(export) = top.prev_named_sibling()
        && export.kind() == "expression_statement"
        && export.child_count() == 1
        && export.child(0).is_some_and(|n| n.kind() == "identifier")
        && source.get(export.byte_range()) == Some("export")
        && source
            .get(export.end_byte()..top.start_byte())
            .is_some_and(|gap| gap.chars().all(char::is_whitespace))
    {
        // The Ecma grammar treats `export\nfunction f` as an identifier
        // statement followed by a declaration, although that newline is
        // valid syntax. Recover only this exact AST shape, not an `export;`
        // statement or a token in a comment, literal or inner scope.
        top = export;
    }
    if lang == Lang::Lean {
        return lean_declaration_bytes(declaration, end);
    }
    // An Elixir definition is a call, with no body to the grammar: its
    // signature ran through the whole module or function. It ends where the
    // `do` block it is given begins, or before the `do:` of its keywords
    // (`def f(x), do: x`).
    let signature_end = match lang {
        Lang::Elixir => elixir_head_end(declaration, source).unwrap_or(signature_end),
        _ => signature_end,
    };
    // A table's signature is its name, not its columns (they are its
    // members); a view's, not its query; a function's, not its body.
    let signature_end = match lang {
        Lang::Sql => {
            let mut cursor = declaration.walk();
            declaration
                .named_children(&mut cursor)
                .find(|c| {
                    matches!(
                        c.kind(),
                        "column_definitions" | "create_query" | "function_body"
                    )
                })
                .map_or(signature_end, |c| c.start_byte())
        }
        _ => signature_end,
    };
    (
        (top.start_byte(), end),
        signature_end,
        top.start_position().row + 1,
    )
}

/// Where the head of an Elixir definition ends (`defmodule Shop.Order`,
/// `def total(order)`, `defimpl Priced, for: Order`): at its `do` block, or
/// before its `do:` keyword. `None` for one with neither — a protocol's
/// `def price(item)`, a `@type`.
fn elixir_head_end(definition: Node, source: &str) -> Option<usize> {
    let mut cursor = definition.walk();
    let mut arguments = None;
    for child in definition.named_children(&mut cursor) {
        match child.kind() {
            "do_block" => return Some(child.start_byte()),
            "arguments" => arguments = Some(child),
            _ => {}
        }
    }
    let arguments = arguments?;
    let mut cursor = arguments.walk();
    let keywords = arguments
        .named_children(&mut cursor)
        .last()
        .filter(|last| last.kind() == "keywords")?;
    let key = keywords.named_child(0)?.child_by_field_name("key")?;
    let written = source.get(key.byte_range())?.trim();
    (written.trim_end_matches(':') == "do")
        .then(|| keywords.prev_named_sibling().map(|head| head.end_byte()))
        .flatten()
}

/// The keywords that may come before a Lean declaration's own (`private`,
/// `noncomputable`, …): tokens of their own in the tree, outside its node.
const LEAN_MODIFIERS: &[&str] = &[
    "noncomputable",
    "partial",
    "protected",
    "private",
    "public",
    "meta",
    "unsafe",
    "scoped",
    "local",
];

/// [`declaration_bytes`] of a Lean declaration ending at byte `end`. It
/// starts at its attributes (`@[simp]`), which wrap it in a `declaration`
/// node, or at the modifiers before it, so its doc is looked for above them
/// and its visibility read from them. Its signature ends where its value or
/// its fields begin (`:=`, `where`, a match alternative): the statement of a
/// theorem, not its proof.
fn lean_declaration_bytes(def: Node, end: usize) -> ((usize, usize), usize, usize) {
    let mut first = def;
    if let Some(wrapper) = def.parent().filter(|p| p.kind() == "declaration") {
        first = wrapper;
    }
    while let Some(modifier) = first
        .prev_sibling()
        .filter(|n| !n.is_named() && LEAN_MODIFIERS.contains(&n.kind()))
    {
        first = modifier;
    }
    let mut cursor = def.walk();
    let signature_end = def
        .children(&mut cursor)
        .find(|c| matches!(c.kind(), ":=" | "where" | "match_arm"))
        .map_or(def.end_byte(), |c| c.start_byte());
    (
        (first.start_byte(), end),
        signature_end,
        first.start_position().row + 1,
    )
}

/// Fold each C++ member list once. The parser excludes comments and literals
/// from access labels, including raw strings and labels on a member's line.
fn cpp_member_access(tree: &Tree, source: &str) -> HashMap<usize, bool> {
    let mut access = HashMap::new();
    // Each node with its parent, carried rather than asked of tree-sitter
    // (which walks down from the root for it).
    let mut todo: Vec<(Node, Option<Node>)> = vec![(tree.root_node(), None)];
    while let Some((node, parent)) = todo.pop() {
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        if node.kind() == "field_declaration_list" {
            let mut public = parent.is_none_or(|p| p.kind() != "class_specifier");
            let mut members: Vec<Node> = children.iter().rev().copied().collect();
            while let Some(child) = members.pop() {
                // Preprocessor branches can contain class-level labels. As
                // before, follow their source order without choosing a build
                // configuration. Expand only conditionals: a nested type's
                // or method's labels must never change its parent's access.
                if matches!(
                    child.kind(),
                    "preproc_if"
                        | "preproc_ifdef"
                        | "preproc_else"
                        | "preproc_elif"
                        | "preproc_elifdef"
                ) {
                    let mut branch_cursor = child.walk();
                    let branch: Vec<Node> = child.named_children(&mut branch_cursor).collect();
                    members.extend(branch.into_iter().rev());
                    continue;
                }
                if child.kind() == "access_specifier" {
                    public = source.get(child.byte_range()) == Some("public");
                } else {
                    access.insert(child.id(), public);
                }
            }
        }
        todo.extend(children.into_iter().map(|c| (c, Some(node))));
    }
    access
}

fn member_access(mut def: Node, access: &HashMap<usize, bool>) -> Option<bool> {
    if access.is_empty() {
        return None;
    }
    for _ in 0..MAX_OWNER_CLIMB {
        if let Some(public) = access.get(&def.id()) {
            return Some(*public);
        }
        def = def.parent()?;
    }
    None
}

/// A TypeScript class field whose value is a function (`handler = () => {…}`)
/// is a method in all but syntax — report it as one, so it is a call-graph
/// node and an explainable function rather than a data member.
///
/// Lean writes several kinds of declaration with one node: a `definition` is
/// a `def` or an `abbrev`, a `theorem` or a `lemma`, or an `instance`, and a
/// `structure` is a `structure` or a `class`. Its keyword says which.
///
/// Python has no constants: a module's assignment is one by its name
/// (`MAX_RETRIES`), else a variable (`logger = make()`, `app = Flask(…)`),
/// or a type when it makes one (`Vector: TypeAlias = …`, `NewType`,
/// `TypeVar`).
/// What a stylesheet's outline entry is called: a rule by its selectors and
/// an at-rule by its head (`@media (max-width: 600px)`), each on one line
/// and cut at 80 chars.
fn stylesheet_name(kind: &str, name: &str) -> String {
    let head = match kind {
        "module" => name.split(['{', ';']).next().unwrap_or(name),
        _ => name,
    };
    one_line(head, 80)
}

/// What a page's `heading` — its source, from its tag to the end — is
/// called: its words, whatever tags are among them, on one line. The link to
/// itself a generated page has after each (`¶`) is none of them. One that is
/// a picture is called by what the picture says it shows; `None` of one that
/// says nothing.
fn heading_words(heading: &str) -> Option<String> {
    let mut words = String::new();
    // Where those of the link being read begin.
    let mut link = None;
    let mut shown = None;
    let mut rest = heading;
    while let Some(at) = rest.find('<') {
        words.push_str(&written_out(&rest[..at]));
        rest = &rest[at + 1..];
        let ends = if rest.starts_with("!--") { "-->" } else { ">" };
        let (tag, after) = rest.split_once(ends).unwrap_or((rest, ""));
        rest = after;
        let name = tag.split(|c: char| c.is_whitespace()).next();
        match name.unwrap_or_default().to_ascii_lowercase().as_str() {
            "a" => link = Some(words.len()),
            "/a" => {
                if let Some(from) = link.take()
                    && !words[from..].contains(char::is_alphanumeric)
                {
                    words.truncate(from);
                }
            }
            "br" | "br/" => words.push(' '),
            "img" => shown = shown.or_else(|| alternative_text(tag)),
            _ => {}
        }
    }
    words.push_str(&written_out(rest));
    let said = |words: &str| Some(one_line(words, 80)).filter(|words| !words.is_empty());
    said(&words).or_else(|| said(&written_out(shown?)))
}

/// What the picture `tag` says it shows, in its `alt`.
fn alternative_text(tag: &str) -> Option<&str> {
    let (_, said) = tag.split_once("alt=")?;
    let quote = said.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    said[1..].split(quote).next()
}

/// `text` of a page, each character it has by a name or a number (`&amp;`,
/// `&#8217;`) written out.
fn written_out(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('&') {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let named = rest[1..].split_once(';').and_then(|(name, after)| {
            let number = name.strip_prefix('#');
            let c = match number.map(|n| (n, n.strip_prefix(['x', 'X']))) {
                Some((_, Some(hex))) => char::from_u32(u32::from_str_radix(hex, 16).ok()?)?,
                Some((decimal, None)) => char::from_u32(decimal.parse().ok()?)?,
                None => match name {
                    "amp" => '&',
                    "lt" => '<',
                    "gt" => '>',
                    "quot" => '"',
                    "apos" => '\'',
                    "nbsp" => ' ',
                    "ndash" => '–',
                    "mdash" => '—',
                    "hellip" => '…',
                    "lsquo" => '‘',
                    "rsquo" => '’',
                    "ldquo" => '“',
                    "rdquo" => '”',
                    "times" => '×',
                    "rarr" => '→',
                    "para" => '¶',
                    "sect" => '§',
                    "copy" => '©',
                    _ => return None,
                },
            };
            Some((c, after))
        });
        match named {
            Some((c, after)) => {
                out.push(c);
                rest = after;
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out.into()
}

/// The level of a page's heading, 1 of an `<h1>` to 6 of an `<h6>`: of the
/// one `name` (`heading_words`) that begins on `line`.
pub fn heading_level(line: &str, name: &str) -> Option<usize> {
    let mut first = None;
    for (at, _) in line.match_indices('<') {
        let heading = &line[at..];
        let &[_, b'h' | b'H', level @ b'1'..=b'6', after, ..] = heading.as_bytes() else {
            continue;
        };
        if after != b'>' && !after.is_ascii_whitespace() {
            continue;
        }
        let level = usize::from(level - b'0');
        first.get_or_insert(level);
        let ends = |at: &usize| {
            let end = heading.get(*at..*at + 3);
            end.is_some_and(|end| end.eq_ignore_ascii_case("</h"))
        };
        let end = heading.match_indices('<').map(|(at, _)| at).find(ends);
        if heading_words(&heading[..end.unwrap_or(heading.len())]).as_deref() == Some(name) {
            return Some(level);
        }
    }
    first
}

/// Whether the key `def` of a key is on that one's own line: the whole of
/// `{ "type": "git" }` is read there.
fn beside_its_holder(def: Node) -> bool {
    let is_key = |n: &Node| matches!(n.kind(), "pair" | "block_mapping_pair" | "flow_pair");
    let holder = std::iter::successors(def.parent(), |n| n.parent()).find(is_key);
    holder.is_some_and(|holder| holder.start_position().row == def.start_position().row)
}

/// What a YAML or a TOML key is called: as it is written, less the quotes
/// round it.
pub(crate) fn key_name(name: &str) -> String {
    let bare = ['"', '\''].iter().find_map(|&quote| {
        let inner = name.strip_prefix(quote)?.strip_suffix(quote)?;
        (!inner.contains(quote)).then_some(inner)
    });
    one_line(bare.unwrap_or(name), 80)
}

/// What an item of a TOML `list` of tables is called: by the list, and the
/// name it gives itself — a `[[bin]]` of `name = "clew"` is `bin clew`.
fn list_item_name(item: Node, list: &str, source: &str) -> String {
    let text = |node: Node| key_name(source.get(node.byte_range()).unwrap_or_default());
    let mut cursor = item.walk();
    let own = item
        .named_children(&mut cursor)
        .filter(|pair| pair.kind() == "pair")
        .find_map(|pair| {
            let (key, value) = (pair.named_child(0)?, pair.named_child(1)?);
            (text(key) == "name" && value.kind() == "string").then(|| text(value))
        });
    match own {
        Some(own) if !own.is_empty() => format!("{} {own}", key_name(list)),
        _ => key_name(list),
    }
}

/// The last line of a YAML or a TOML key and what it holds: of the last
/// thing in it. To the grammar a TOML table runs on to the head of the
/// next, over what is written over that one, and a YAML file's last key
/// over the blank lines after it.
fn last_line_of_key(def: Node, source: &str) -> usize {
    let mut last = def;
    // (A text over lines, `run: |`, is in its node and in none under it.)
    while last.kind() != "block_scalar" {
        let mut cursor = last.walk();
        let under = last
            .children(&mut cursor)
            .filter(|child| child.kind() != "comment")
            .last();
        let Some(child) = under else {
            break;
        };
        last = child;
    }
    let text = source.get(last.byte_range()).unwrap_or_default();
    last.start_position().row + 1 + text.trim_end().matches('\n').count()
}

/// `text` on one line, its runs of whitespace one space, cut at `max`
/// chars with an ellipsis.
fn one_line(text: &str, max: usize) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let line = words.join(" ");
    match line.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line,
    }
}

/// The part of a JavaScript or TypeScript statement that binds `name`,
/// `def` being the statement or that part of it: `b = 2` of `var a = 1,
/// b = 2;`. `None` of any other definition.
fn ecma_part<'t>(def: Node<'t>, name: Node<'t>) -> Option<Node<'t>> {
    match def.kind() {
        "variable_declarator" => Some(def),
        "lexical_declaration" | "variable_declaration" => {
            name.parent().filter(|p| p.kind() == "variable_declarator")
        }
        _ => None,
    }
}

/// What declares the binding `part` of a JavaScript or TypeScript file,
/// which a query named by `def`, its statement or itself: the statement,
/// `const` and all — or, of one that declares several, its own part, where
/// each had the first one's line. An exported one's is the statement: its
/// `export` is every name's.
fn ecma_declaration<'t>(def: Node<'t>, part: Node<'t>) -> Node<'t> {
    let statement = match def.kind() {
        "variable_declarator" => def.parent(),
        _ => Some(def),
    };
    let Some(statement) =
        statement.filter(|s| matches!(s.kind(), "lexical_declaration" | "variable_declaration"))
    else {
        return def;
    };
    let exported = statement
        .parent()
        .is_some_and(|p| p.kind() == "export_statement");
    let mut cursor = statement.walk();
    let several = statement
        .named_children(&mut cursor)
        .filter(|n| n.kind() == "variable_declarator")
        .nth(1)
        .is_some();
    match several && !exported {
        true => part,
        false => statement,
    }
}

/// The function or the class that JavaScript's or TypeScript's `def` is, or
/// gives a name to: the value of a binding's part of its statement
/// ([`ecma_part`]), of an assignment, an object's entry, a class's field or
/// a default export — through what else it is assigned to (`var Cache =
/// module.exports = function …`), and through a wrapper that makes a
/// component or a callback of one: `memo(…)`, `forwardRef(…)`,
/// `observer(…)`, `useCallback(…)`.
fn ecma_value<'t>(def: Node<'t>, source: &str) -> Option<Node<'t>> {
    let is_function = |n: &Node| {
        matches!(
            n.kind(),
            "arrow_function" | "function_expression" | "function" | "generator_function"
        )
    };
    let mut value = match def.kind() {
        "function_expression" | "generator_function" | "class" => def,
        "assignment_expression" => def.child_by_field_name("right")?,
        _ => def.child_by_field_name("value")?,
    };
    while value.kind() == "assignment_expression" {
        value = value.child_by_field_name("right")?;
    }
    if is_function(&value) || value.kind() == "class" {
        return Some(value);
    }
    if value.kind() != "call_expression" {
        return None;
    }
    let callee = value
        .child_by_field_name("function")
        .map(|f| match f.kind() {
            "member_expression" => f.child_by_field_name("property").unwrap_or(f),
            _ => f,
        });
    let wraps = callee
        .and_then(|c| source.get(c.byte_range()))
        .is_some_and(|c| {
            matches!(
                c,
                "memo" | "forwardRef" | "observer" | "useCallback" | "lazy"
            )
        });
    value
        .child_by_field_name("arguments")
        .filter(|_| wraps)
        .and_then(|a| a.named_child(0))
        .filter(is_function)
}

/// What a JavaScript or TypeScript module's binding is, by the value of its
/// `part` of the statement: a function or a class ([`ecma_value`]), and
/// otherwise a constant (`const`) or a variable (`let`, `var`).
fn ecma_binding_kind(part: Node, source: &str) -> &'static str {
    match ecma_value(part, source) {
        Some(value) if value.kind() == "class" => return "class",
        Some(_) => return "function",
        None => {}
    }
    match part.parent().and_then(|s| s.child(0)).map(|k| k.kind()) {
        Some("const") => "constant",
        _ => "variable",
    }
}

/// Whether JavaScript's `def` assigns to `module.exports`: a name that is
/// the module's, and says nothing of what it is given.
fn names_the_module(def: Node, source: &str) -> bool {
    def.kind() == "assignment_expression"
        && def
            .child_by_field_name("left")
            .and_then(|left| source.get(left.byte_range()))
            .is_some_and(|left| matches!(left, "module.exports" | "exports"))
}

/// An entry of the outline that is a JavaScript or TypeScript function or
/// class, or what one is bound to.
struct Named {
    entry: usize,
    /// Where the function or class is written.
    value: usize,
    /// Whether it is bound to `module.exports`, and has a name of its own.
    by_exports: bool,
}

/// Of the entries of `out` that are one function or class, drops all but the
/// one it is known by: `const add = function sum() {…}` gives it two names,
/// and the grammar's own query lists a binding Clew's lists as well, so it
/// was there twice, with two circles to tick. It goes by the outermost of
/// them, which others call it by — but by its own for `module.exports =
/// function Cache() {…}`.
fn drop_named_again(out: &mut Vec<Located>, named: &[Named]) {
    let rank = |n: &Named| {
        let (start, end) = out[n.entry].declaration;
        (n.by_exports, start, std::cmp::Reverse(end), n.entry)
    };
    let mut known: HashMap<usize, &Named> = HashMap::new();
    for n in named {
        let best = known.entry(n.value).or_insert(n);
        if rank(n) < rank(best) {
            *best = n;
        }
    }
    let mut drop = vec![false; out.len()];
    for n in named {
        drop[n.entry] = known[&n.value].entry != n.entry;
    }
    let mut index = 0;
    out.retain(|_| {
        index += 1;
        !drop[index - 1]
    });
}

fn refine_kind<'a>(def: Node, kind: &'a str, lang: Lang, name: &str, source: &str) -> &'a str {
    let function_valued = || {
        def.child_by_field_name("value")
            .is_some_and(|v| matches!(v.kind(), "arrow_function" | "function_expression"))
    };
    match lang {
        Lang::JavaScript | Lang::TypeScript | Lang::Tsx if kind == "field" && function_valued() => {
            "method"
        }
        Lang::Lean => {
            let keyword = def
                .child_by_field_name("kind")
                .or_else(|| def.child(0))
                .map_or("", |k| k.kind());
            match (def.kind(), keyword) {
                ("definition", "theorem" | "lemma") => "theorem",
                ("definition", "instance") => "instance",
                ("structure", "class") => "class",
                _ => kind,
            }
        }
        Lang::Python if kind == "constant" => python_assignment_kind(def, name, source),
        Lang::Lua if kind == "constant" => crate::lua::table_kind(def, name, source),
        // A computed property is code run on each read: a method read as
        // a property (see `Located::accessed`).
        Lang::Swift if kind == "property" && crate::swift::computed(def) => "method",
        // A lemma is a method by another keyword, alone or after `least`,
        // `greatest` or `twostate`: a proof, as a Lean theorem is.
        Lang::Dafny if def.kind() == "method_decl" => {
            let mut cursor = def.walk();
            let lemma = def
                .children(&mut cursor)
                .take(2)
                .any(|k| matches!(k.kind(), "lemma" | "colemma"));
            if lemma { "theorem" } else { kind }
        }
        // A state variable declared `constant` is one.
        Lang::Solidity
            if def.kind() == "state_variable_declaration" && {
                let mut cursor = def.walk();
                def.children(&mut cursor).any(|c| c.kind() == "constant")
            } =>
        {
            "constant"
        }
        _ => kind,
    }
}

/// What a Python module's assignment `def` to `name` declares: a type
/// (annotated `TypeAlias`, or made by `NewType`, `TypeVar`, `ParamSpec`,
/// `TypeVarTuple` or `TypeAliasType`), a constant (named in capitals, as
/// PEP 8 has constants named), else a variable.
fn python_assignment_kind(def: Node, name: &str, source: &str) -> &'static str {
    let text = |node: Node| source.get(node.byte_range()).unwrap_or("");
    let last = |path: &str| path.rsplit('.').next().unwrap_or(path).trim().to_string();
    let annotated_alias = def
        .child_by_field_name("type")
        .is_some_and(|t| last(text(t)) == "TypeAlias");
    let made_type = def
        .child_by_field_name("right")
        .filter(|r| r.kind() == "call")
        .and_then(|call| call.child_by_field_name("function"))
        .is_some_and(|f| {
            matches!(
                last(text(f)).as_str(),
                "NewType" | "TypeVar" | "ParamSpec" | "TypeVarTuple" | "TypeAliasType"
            )
        });
    if annotated_alias || made_type {
        "type"
    } else if name.chars().any(|c| c.is_ascii_uppercase())
        && !name.chars().any(|c| c.is_lowercase())
    {
        "constant"
    } else {
        "variable"
    }
}

/// The scope a Python function `def` is declared in (its block's first
/// byte), and whether it is an `@overload` stub: `@overload` or
/// `@typing.overload` above it.
fn python_overload(def: Node, source: &str) -> (usize, bool) {
    let decorated = def.parent().filter(|p| p.kind() == "decorated_definition");
    let statement = decorated.unwrap_or(def);
    let scope = statement.parent().map_or(0, |scope| scope.start_byte());
    let Some(decorated) = decorated else {
        return (scope, false);
    };
    let mut cursor = decorated.walk();
    let stub = decorated
        .children(&mut cursor)
        .filter(|c| c.kind() == "decorator")
        .filter_map(|c| source.get(c.byte_range()))
        .any(|text| {
            let name = text.trim_start_matches('@').trim();
            name.rsplit('.').next().unwrap_or(name).trim() == "overload"
        });
    (scope, stub)
}

/// Drops the `@overload` stubs of `out` that a later definition of the
/// same name in the same scope follows — the implementation, or in a
/// stub file the last overload: one entry for the function, where the
/// outline listed it once per signature. `overloads` holds Python
/// functions' indices in `out`, their scopes, and which are stubs.
fn drop_overload_stubs(out: &mut Vec<Located>, overloads: &[(usize, usize, bool)]) {
    if !overloads.iter().any(|&(_, _, stub)| stub) {
        return;
    }
    let mut drop = vec![false; out.len()];
    for &(i, scope, stub) in overloads {
        if !stub {
            continue;
        }
        let name = &out[i].symbol.name;
        let line = out[i].symbol.line;
        drop[i] = overloads.iter().any(|&(j, other, _)| {
            other == scope && out[j].symbol.name == *name && out[j].symbol.line > line
        });
    }
    let mut index = 0;
    out.retain(|_| {
        index += 1;
        !drop[index - 1]
    });
}

/// Whether the Python definition `def` is a property's: decorated
/// `@property`, `@cached_property` (`functools.`'s too), or as a property's
/// `@name.setter`, `.getter` or `.deleter` (see [`Located::accessed`]).
fn python_property(def: Node, source: &str) -> bool {
    let Some(decorated) = def.parent().filter(|p| p.kind() == "decorated_definition") else {
        return false;
    };
    let mut cursor = decorated.walk();
    decorated
        .children(&mut cursor)
        .filter(|c| c.kind() == "decorator")
        .filter_map(|c| source.get(c.byte_range()))
        .any(|text| {
            let name = text.trim_start_matches('@').trim();
            let name = name.split('(').next().unwrap_or(name).trim();
            matches!(
                name.rsplit('.').next().unwrap_or(name),
                "property" | "cached_property" | "abstractproperty"
            ) || [".setter", ".getter", ".deleter"]
                .iter()
                .any(|end| name.ends_with(end))
        })
}

/// A Lean declaration's whole name: `Group.toMonoid` is several `name` nodes
/// (`Group`, `.`, `toMonoid`), each of which the outline query matches.
fn lean_name<'a>(def: Node, source: &'a str) -> Option<&'a str> {
    let mut cursor = def.walk();
    let parts: Vec<Node> = def.children_by_field_name("name", &mut cursor).collect();
    let (first, last) = (parts.first()?, parts.last()?);
    source.get(first.start_byte()..last.end_byte())
}

/// Whether `node` has a named child of `kind`.
fn has_child(node: Node, kind: &str) -> bool {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).any(|c| c.kind() == kind)
}

/// `(decl_line, body)` for a definition node (see [`Located`]).
fn shape_of(def: Node, lang: Lang) -> (usize, Option<(usize, usize)>) {
    let first = |n: Node| n.start_position().row + 1;
    let last = |n: Node| n.end_position().row + 1;
    let whole = Some((first(def), last(def)));
    match lang {
        // The tag names the `function_declarator` alone (`foo(void)`), for a
        // definition and a prototype alike; the statement holding it decides
        // which one this is, and where the declaration starts.
        Lang::C | Lang::Cpp => {
            if def.kind() != "function_declarator" {
                let top = template_wrapper(def);
                return (first(top), whole);
            }
            let mut node = def;
            while let Some(parent) = node.parent() {
                match parent.kind() {
                    "pointer_declarator"
                    | "reference_declarator"
                    | "parenthesized_declarator"
                    | "attributed_declarator"
                    | "function_declarator" => node = parent,
                    "function_definition" => {
                        let top = template_wrapper(parent);
                        return (first(top), Some((first(top), last(parent))));
                    }
                    "declaration" | "field_declaration" => {
                        return (first(template_wrapper(parent)), None);
                    }
                    // A declarator in a parameter list, a typedef, … : not a
                    // function this file defines or declares at top level.
                    _ => return (first(def), None),
                }
            }
            (first(def), None)
        }
        // Dart has no node spanning a signature and its body: the body is the
        // next sibling of the (method) signature, and an abstract method has
        // none.
        Lang::Dart => {
            let anchor = match def.parent() {
                Some(p) if p.kind() == "method_signature" => p,
                _ => def,
            };
            if !matches!(
                anchor.kind(),
                "method_signature" | "function_signature" | "getter_signature" | "setter_signature"
            ) {
                return (first(def), whole);
            }
            let body = anchor
                .next_named_sibling()
                .filter(|n| n.kind() == "function_body")
                .map(|b| (first(anchor), last(b)));
            (first(anchor), body)
        }
        Lang::TypeScript | Lang::Tsx => match def.kind() {
            "function_signature" | "method_signature" | "abstract_method_signature" => {
                (first(def), None)
            }
            _ => (first(def), whole),
        },
        // An external (assembly-backed) function has no body.
        Lang::Go => match def.kind() {
            "function_declaration" | "method_declaration"
                if def.child_by_field_name("body").is_none() =>
            {
                (first(def), None)
            }
            _ => (first(def), whole),
        },
        // Interface and abstract methods have no body.
        Lang::Java => match def.kind() {
            "method_declaration" if def.child_by_field_name("body").is_none() => (first(def), None),
            _ => (first(def), whole),
        },
        // Interface and abstract methods have no body.
        Lang::CSharp | Lang::Php => match def.kind() {
            "method_declaration" if def.child_by_field_name("body").is_none() => (first(def), None),
            _ => (first(def), whole),
        },
        // A trait's required method (`fn area(&self) -> f64;`) has no body.
        Lang::Rust | Lang::Rattle => match def.kind() {
            "function_signature_item" => (first(def), None),
            _ => (first(def), whole),
        },
        Lang::Python | Lang::JavaScript | Lang::Sql | Lang::Lean => (first(def), whole),
        Lang::Ruby | Lang::Erlang | Lang::Haskell | Lang::Zig | Lang::Lua => (first(def), whole),
        // A name's type, then the equations that define it
        // ([`crate::antt::shape`]).
        Lang::Antt => crate::antt::shape(def),
        // A trait's or a service's function may be its signature alone.
        Lang::Blood => match def.kind() {
            "fn_item" if def.child_by_field_name("body").is_none() => (first(def), None),
            _ => (first(def), whole),
        },
        // An interface's or an abstract class's function has no body.
        Lang::Kotlin => match def.kind() {
            "function_declaration" if !has_child(def, "function_body") => (first(def), None),
            _ => (first(def), whole),
        },
        // A trait's abstract `def area: Double` is a declaration.
        Lang::Scala => match def.kind() {
            "function_declaration" => (first(def), None),
            _ => (first(def), whole),
        },
        Lang::Elixir => (first(def), whole),
        // A trait's method, a lemma taken on trust or a function left to an
        // `{:extern}` has no body.
        Lang::Dafny => match def.kind() {
            "method_decl" | "constructor_decl" | "iterator_decl"
                if !has_child(def, "block_statement") =>
            {
                (first(def), None)
            }
            "function_decl" if !has_child(def, "function_body") => (first(def), None),
            _ => (first(def), whole),
        },
        // An interface's function, an abstract contract's unimplemented
        // one (and a modifier's) has no body.
        Lang::Solidity => match def.kind() {
            "function_definition" | "modifier_definition" | "fallback_receive_definition"
                if def.child_by_field_name("body").is_none() =>
            {
                (first(def), None)
            }
            _ => (first(def), whole),
        },
        // A protocol's requirement has no body.
        Lang::Swift if crate::swift::bodyless(def) => (first(def), None),
        Lang::Swift => (first(def), whole),
        Lang::Latex | Lang::Bibtex | Lang::Typst => (first(def), whole),
        // (A key's lines are [`last_line_of_key`]'s.)
        Lang::Yaml | Lang::Toml => (first(def), None),
        Lang::Json
        | Lang::Bash
        | Lang::Html
        | Lang::Css
        | Lang::Scss
        | Lang::Less
        | Lang::Vue
        | Lang::Svelte
        | Lang::Astro => (first(def), whole),
    }
}

/// Deepest a definition is outlined at, in tree levels. Real code defines
/// things a few dozen levels down at most; a file nesting deeper (a minified
/// bundle, or one a repository crafts) has its deeper definitions left out
/// rather than cost depth² each.
const MAX_DEF_DEPTH: u32 = 256;

/// Most ancestors [`owner_of`] climbs looking for an enclosing body. A
/// definition sits a few levels below its body; the bound only matters for a
/// pathological nesting (a minified bundle), where it keeps the outline linear.
const MAX_OWNER_CLIMB: usize = 256;

/// The [`Owner`] of a definition node.
fn owner_of(def: Node, source: &str, lang: Lang) -> Owner {
    let mut node = def;
    let mut scope = None;
    for _ in 0..MAX_OWNER_CLIMB {
        let Some(parent) = node.parent() else {
            break;
        };
        node = parent;
        // (Blood's types, and what holds functions there, keep their
        // members between their own braces with no body node around
        // them — under names that are Rust's for other things.)
        if is_scope(parent.kind()) || (lang == Lang::Blood && crate::blood::holds(parent.kind())) {
            scope = Some(parent);
            break;
        }
    }
    let scope = scope.unwrap_or(node);
    Owner {
        scope: (scope.start_byte(), scope.end_byte()),
        member_of: match lang {
            Lang::Cpp => cpp_member_of(def, scope, source),
            // `function Cart:add` is `Cart`'s, written apart from it.
            Lang::Lua => crate::lua::member_of(def, source),
            // As `fn Line.total` is `Line`'s.
            Lang::Blood => crate::blood::member_of(def, source),
            _ => None,
        },
    }
}

/// See [`Owner::member_of`].
fn cpp_member_of(def: Node, scope: Node, source: &str) -> Option<String> {
    let text = |n: Node| source.get(n.byte_range());
    // Out of class: the qualifier right before the name. `a::b::c` nests to
    // the right (`a` :: (`b` :: `c`)), so descend to the innermost one.
    if def.kind() == "function_declarator"
        && let Some(mut q) = def
            .child_by_field_name("declarator")
            .filter(|d| d.kind() == "qualified_identifier")
    {
        while let Some(inner) = q
            .child_by_field_name("name")
            .filter(|n| n.kind() == "qualified_identifier")
        {
            q = inner;
        }
        return q.child_by_field_name("scope").and_then(text).map(type_name);
    }
    // In a class or namespace body: that class's or namespace's name.
    let holder = scope.parent()?;
    matches!(
        holder.kind(),
        "class_specifier" | "struct_specifier" | "union_specifier" | "namespace_definition"
    )
    .then(|| holder.child_by_field_name("name"))
    .flatten()
    .and_then(text)
    .map(type_name)
}

/// The last `::` segment of a C++ name, template arguments dropped:
/// `ns::Box<T>` → `Box`.
fn type_name(qualified: &str) -> String {
    let last = qualified.rsplit("::").next().unwrap_or(qualified);
    last.split('<').next().unwrap_or(last).trim().to_string()
}

/// Whether a node kind is a body that owns the definitions directly inside
/// it, across the grammars (class/interface/enum bodies, blocks, object
/// literals and types, namespace and field lists, file roots).
fn is_scope(kind: &str) -> bool {
    kind.ends_with("_body")
        || matches!(
            kind,
            "block"
                | "statement_block"
                | "compound_statement"
                | "declaration_list"
                | "field_declaration_list"
                | "object"
                | "object_type"
                | "program"
                | "module"
                | "translation_unit"
                | "source_file"
                | "compilation_unit"
                // Dafny's classes, traits and datatypes hold their members
                // between their own braces, with no body node around them.
                | "class_decl"
                | "trait_decl"
                | "datatype_decl"
                | "newtype_decl"
                | "synonym_type_decl"
        )
}

/// `node`, or the `template <…>` declaration(s) wrapping it.
fn template_wrapper(node: Node) -> Node {
    let mut top = node;
    while let Some(parent) = top.parent() {
        if parent.kind() == "template_declaration" {
            top = parent;
        } else {
            break;
        }
    }
    top
}

/// The container of a Rust method, associated type or associated constant
/// (see [`Container`]): a `type Item = …;` inside an `impl` is the impl's,
/// not a type of the module — the docs index names it an associated type for
/// that reason — and a trait's `const MAX: u32;` is as public as the trait.
fn container_of(def: Node, lang: Lang) -> Option<Container> {
    match lang {
        Lang::Rust | Lang::Rattle => {
            if !matches!(
                def.kind(),
                "function_item"
                    | "function_signature_item"
                    | "type_item"
                    | "associated_type"
                    | "const_item"
            ) {
                return None;
            }
            let list = def.parent().filter(|p| p.kind() == "declaration_list")?;
            let owner = list.parent()?;
            match owner.kind() {
                "trait_item" => Some(Container::Trait),
                "impl_item" if owner.child_by_field_name("trait").is_some() => {
                    Some(Container::TraitImpl)
                }
                "impl_item" => Some(Container::Impl),
                _ => None,
            }
        }
        Lang::Python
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
        | Lang::Scss
        | Lang::Less
        | Lang::Vue
        | Lang::Svelte
        | Lang::Astro
        | Lang::Zig
        | Lang::Sql
        | Lang::Lean
        | Lang::Php
        | Lang::Ruby
        | Lang::CSharp
        | Lang::Erlang
        | Lang::Haskell
        | Lang::Kotlin
        | Lang::Scala
        | Lang::Elixir
        | Lang::Dafny
        | Lang::Blood
        | Lang::Antt
        | Lang::Solidity
        | Lang::Lua
        | Lang::Swift
        | Lang::Latex
        | Lang::Bibtex
        | Lang::Typst => None,
    }
}

/// Everything clew reads off one file's syntax tree — outline, imports, call
/// sites — from a SINGLE parse. The explain gatherer used to parse every file
/// four times for these (twice for the outline alone).
#[derive(Debug, Clone)]
pub struct Analysis {
    /// The language the file was parsed as (a C++ `.h` reads as C++).
    pub lang: Lang,
    pub symbols: Vec<Located>,
    pub imports: Vec<crate::imports::RawImport>,
    pub calls: Vec<crate::projectcalls::CallSite>,
    /// The class each callable belongs to (`projectcalls::owners_in`).
    pub owners: std::collections::HashMap<usize, String>,
    /// The file's package and its types' bases (`projectcalls::context_in`).
    pub context: crate::projectcalls::FileContext,
}

impl Analysis {
    /// The callable named `name` with same-name ordinal `ordinal` (numbered
    /// as [`fn_ordinals`] numbers them) — the definition an
    /// `explain::Node::Function` / `projectcalls::SymKey` identity names.
    pub fn function(&self, name: &str, ordinal: u32) -> Option<&Located> {
        let same: Vec<&Located> = self
            .symbols
            .iter()
            .filter(|l| l.symbol.name == name)
            .collect();
        let ordinals = Ordinals::new(
            same.iter()
                .map(|l| (name, is_callable(&l.symbol.kind), l.symbol.line)),
        );
        same.into_iter()
            .find(|l| is_callable(&l.symbol.kind) && ordinals.of(&name, l.symbol.line) == ordinal)
    }

    /// The call sites `item`'s OWN body makes: attributed to its name, on a
    /// line of its body, and not inside a same-name function nested in it.
    ///
    /// The name alone is not an identity. A file's second `new` (another
    /// impl's) is attributed under the same name as the first, so filtering by
    /// name listed the first `new`'s callees as the second's. Nothing for a
    /// declaration without a body.
    pub fn calls_made_by<'a>(
        &'a self,
        item: &'a Located,
    ) -> impl Iterator<Item = &'a crate::projectcalls::CallSite> + 'a {
        let name = item.symbol.name.as_str();
        let span = item.body;
        // Same-name callables whose bodies sit strictly inside this one's:
        // their calls carry the same caller name but are theirs.
        let nested: Vec<(usize, usize)> = span
            .map(|(first, last)| {
                self.symbols
                    .iter()
                    .filter(|l| {
                        l.symbol.name == name
                            && is_callable(&l.symbol.kind)
                            && !std::ptr::eq(*l, item)
                    })
                    .filter_map(|l| l.body)
                    .filter(|&(f, e)| first <= f && e <= last && (f, e) != (first, last))
                    .collect()
            })
            .unwrap_or_default();
        self.calls.iter().filter(move |c| {
            c.caller.as_deref() == Some(name)
                && span.is_some_and(|(first, last)| (first..=last).contains(&c.line))
                && !nested.iter().any(|&(f, e)| (f..=e).contains(&c.line))
        })
    }
}

/// Parse `source` once and derive its [`Analysis`]. `None` for an unknown
/// language key or a parser failure. Blocking; run off the UI thread.
pub fn analyze(source: &str, lang_key: &str) -> Option<Analysis> {
    analyze_impl(source, lang_key, false)
}

/// A Play template (Twirl: `app/views/index.scala.html`) as the one
/// function it compiles to, named by its file (`index`, of package
/// `views.html`), at its parameter line (`@(users: Seq[User])`): what a
/// controller calls, as `views.html.index(users)` or Java's
/// `views.html.index.render(users)`. `None` for any other file.
pub fn twirl_template(rel: &str, content: &str) -> Option<Located> {
    let file = rel.rsplit(['/', '\\']).next()?;
    let (stem, format) = file.rsplit_once(".scala.")?;
    if !matches!(format, "html" | "txt" | "xml" | "js")
        || stem.is_empty()
        || !stem.chars().all(|c| c == '_' || c.is_alphanumeric())
    {
        return None;
    }
    let mut at = 0;
    let mut signature = (1, 0, 0);
    for (i, line) in content.lines().enumerate() {
        if line.trim_start().starts_with("@(") {
            signature = (i + 1, at, at + line.len());
            break;
        }
        at += line.len() + 1;
    }
    let (line, start, end) = signature;
    Some(Located {
        symbol: Symbol {
            name: stem.to_string(),
            kind: "function".to_string(),
            line,
            end_line: content.lines().count().max(line),
        },
        declaration: (start, content.len()),
        signature_end: end,
        cpp_public: None,
        decl_line: line,
        body: None,
        container: None,
        owner: Owner {
            scope: (0, content.len()),
            member_of: None,
        },
        accessed: false,
        internal: false,
        cpp_only: false,
    })
}

/// [`analyze`] with Rust imports scoped to their file's module, for a local or
/// server project index. Reuses the same tree for inline-module scope instead
/// of parsing a second time; other languages' imports are unchanged.
pub fn analyze_scoped(source: &str, lang_key: &str) -> Option<Analysis> {
    analyze_impl(source, lang_key, true)
}

fn analyze_impl(source: &str, lang_key: &str, scope_rust: bool) -> Option<Analysis> {
    let (lang, source) = crate::highlight::read_as(lang_key, source)?;
    let source = &*source;
    let tree = crate::highlight::parse(source, lang)?;
    Some(analysis_of(&tree, source, lang, scope_rust))
}

/// [`analyze`] off a parse its caller has: `tree` is `source` parsed as
/// `lang`, the two as [`crate::highlight::read_as`] gives them — a
/// component file's script, any other file's own text. For a caller that
/// reads more off the file's tree than its outline (an Explain All pass,
/// which builds the project's graphs from the same files): the file is
/// parsed once for both.
pub fn analyze_parsed(tree: &Tree, source: &str, lang: Lang) -> Analysis {
    analysis_of(tree, source, lang, false)
}

fn analysis_of(tree: &Tree, source: &str, lang: Lang, scope_rust: bool) -> Analysis {
    // A page or a stylesheet is indexed for what it loads (`<script src>`,
    // `@import`), not for its ids and rules: those are its outline, not
    // symbols for the project's search.
    if matches!(lang, Lang::Html | Lang::Css | Lang::Scss | Lang::Less) {
        return Analysis {
            lang,
            symbols: Vec::new(),
            imports: crate::imports::imports_in(tree, source, lang),
            calls: Vec::new(),
            owners: Default::default(),
            context: Default::default(),
        };
    }
    if lang.is_document() {
        let document = crate::passages::read(source, tree, lang);
        return Analysis {
            lang,
            symbols: document.located(source),
            calls: document.calls(source),
            owners: Default::default(),
            context: document.context(source),
            imports: document.imports,
        };
    }
    let symbols = located_in(tree, source, lang);
    let mut imports = crate::imports::imports_in(tree, source, lang);
    if scope_rust && lang.is_rust_like() {
        imports = crate::rustscope::scope_rust_imports_in(tree, source, imports, lang);
    }
    let calls = crate::projectcalls::calls_in(tree, source, lang, &symbols);
    let owners = match lang {
        Lang::Lean => lean_owners(source, &symbols),
        _ => crate::projectcalls::owners_in(tree, source, lang, &symbols),
    };
    let context = crate::projectcalls::context_in(source, lang, &symbols);
    Analysis {
        lang,
        symbols,
        imports,
        calls,
        owners,
        context,
    }
}

/// [`analyze`] for a caller that needs only the definitions (and their body
/// spans): one parse, no import or call-site pass — `imports` and `calls` are
/// left empty. `None` for an unknown language key or a parser failure.
pub fn analyze_definitions(source: &str, lang_key: &str) -> Option<Analysis> {
    let (lang, source) = crate::highlight::read_as(lang_key, source)?;
    let source = &*source;
    let tree = crate::highlight::parse(source, lang)?;
    Some(Analysis {
        lang,
        symbols: located_in(&tree, source, lang),
        imports: Vec::new(),
        calls: Vec::new(),
        owners: Default::default(),
        context: Default::default(),
    })
}

/// Whether the function/method named `name` at 1-based `line1` in `lines` (the
/// file split into lines) is a test. Rust: a `#[…test…]` attribute on or
/// above the definition (`#[test]`, `#[tokio::test]`, `#[rstest]`,
/// `#[test_case(…)]`, …). Java: a JUnit test annotation (`@Test`,
/// `@ParameterizedTest`, …). Go/Python: the standard test-name convention.
/// Pure text, no tree-sitter. Lives in clew-core so the client's index and
/// the server's project-symbol snapshot classify identically.
///
/// One symbol's, reading the file down to it; for each of a file's,
/// [`EntryPoints::is_test`] reads the file once.
pub fn is_test_fn(lines: &[&str], line1: usize, name: &str, lang: &str) -> bool {
    EntryPoints::new(lines, lang, "").is_test(line1, name)
}

/// The JUnit annotations that make a method a test.
const TEST_ANNOTATIONS: &[&str] = &[
    "Test",
    "ParameterizedTest",
    "RepeatedTest",
    "TestFactory",
    "TestTemplate",
];

/// Whether one Rust attribute marks a test. `rest` is its text after `#[`
/// (see [`rust_leading_attributes`]).
///
/// Only the attribute PATH decides, plus the two attributes that carry a
/// condition. A `test` substring anywhere else belongs to somebody's feature
/// name or string literal — `#[cfg(feature = "contest")]`,
/// `#[serde(rename = "latest")]` — and matching those filed ordinary
/// functions under Tests and dropped them from the uncalled-function analysis.
fn attr_marks_test(rest: &str) -> bool {
    attr_test(rest, true)
}

/// Whether one Rust attribute makes its function a test the harness runs:
/// [`attr_marks_test`], but for `#[cfg(test)]` — a function only compiled
/// for tests is a helper of theirs, which the harness lists no test for.
fn attr_runs_test(rest: &str) -> bool {
    attr_test(rest, false)
}

/// Whether an inline Rust module is compiled for tests only: `#[cfg(test)]`
/// among the attributes above the `mod_item` `module`.
fn rust_test_only(module: Node, source: &str) -> bool {
    rust_attributes_above(module, source).any(|rest| {
        let rest = crate::highlight::without_string_literals(rest, &['"']);
        let path = rest.split(['(', '=', ']', ' ', '\t']).next().unwrap_or("");
        path.trim() == "cfg" && attr_args(&rest).is_some_and(mentions_cfg_test)
    })
}

/// The attributes written above the Rust item `item`, each from after its
/// `#[`, nearest first: the `attribute_item`s before it, comments between
/// them passed over.
fn rust_attributes_above<'a>(item: Node, source: &'a str) -> impl Iterator<Item = &'a str> {
    std::iter::successors(item.prev_sibling(), |n| n.prev_sibling())
        .take_while(|n| {
            matches!(
                n.kind(),
                "attribute_item" | "line_comment" | "block_comment"
            )
        })
        .filter(|n| n.kind() == "attribute_item")
        .filter_map(move |n| source.get(n.byte_range())?.strip_prefix("#["))
}

/// Whether the Rust function `function` (a `function_item`) is a test its
/// harness runs: one of the attributes above it says so (`#[test]`,
/// `#[tokio::test]`, `#[rstest]`). Not `#[cfg(test)]` alone, which
/// [`EntryPoints::is_test`] takes for test code — it is, and no test: Run
/// Test on such a helper built the tests and found none of its name.
pub(crate) fn rust_harness_test(function: Node, source: &str) -> bool {
    rust_attributes_above(function, source).any(attr_runs_test)
}

/// Whether `node` is written in an inline Rust module compiled for tests
/// only (`#[cfg(test)] mod tests { … }`), however deep: test code, whatever
/// marks it.
pub(crate) fn rust_in_test_module(node: Node, source: &str) -> bool {
    std::iter::successors(node.parent(), |n| n.parent())
        .any(|n| n.kind() == "mod_item" && rust_test_only(n, source))
}

/// [`attr_marks_test`], `#[cfg(test)]` taken for a mark (`cfg`) or not.
fn attr_test(rest: &str, cfg: bool) -> bool {
    // Blank the string literals FIRST, so no later step can read inside one.
    // Doing it with a bare-token scan instead was not enough: the tokenizer
    // split on every non-word character, so `feature = "test-utils"` still
    // yielded a `test` token off the hyphen. Double quotes only: a `'` in an
    // attribute is a lifetime far more often than a char literal. (A raw
    // string's `\` is not an escape, so `r"a\"` is blanked one character
    // short — harmless, since the result is only scanned for bare words.)
    let rest = crate::highlight::without_string_literals(rest, &['"']);
    let path = rest
        .split(['(', '=', ']', ' ', '\t'])
        .next()
        .unwrap_or_default()
        .trim();
    // `#[tokio::test]`, `#[test_log::test]`: the final segment is the marker.
    let seg = path.rsplit("::").next().unwrap_or(path);
    // `#[cfg(test)]` directly on the item — it exists only in a test build.
    if seg == "cfg" {
        return cfg && attr_args(&rest).is_some_and(mentions_cfg_test);
    }
    // `#[cfg_attr(<condition>, <attr>, …)]` applies the attributes when the
    // condition holds, so only the attributes decide. Reading the condition
    // too would call `#[cfg_attr(test, derive(Debug))]` a test.
    if seg == "cfg_attr" {
        let Some(args) = attr_args(&rest) else {
            return false;
        };
        return top_level_parts(args)
            .into_iter()
            .skip(1)
            .any(|part| attr_test(part, cfg));
    }
    // `test`, `test_case`, `wasm_bindgen_test`, `traced_test`, `rstest`;
    // quickcheck's `#[quickcheck]`, which makes the function a test.
    seg == "test"
        || seg.starts_with("test_")
        || seg.ends_with("_test")
        || seg == "rstest"
        || seg == "quickcheck"
}

/// What sits between an attribute's first `(` and its matching `)`, or `None`
/// when it takes no arguments.
fn attr_args(rest: &str) -> Option<&str> {
    let open = rest.find('(')?;
    let mut depth = 0usize;
    for (i, c) in rest[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&rest[open + 1..open + i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// `args` split on the commas at paren depth 0, each part trimmed.
fn top_level_parts(args: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (i, c) in args.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(args[start..i].trim());
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(args[start..].trim());
    out
}

/// Whether a cfg predicate holds only in a test build: a bare `test` token
/// under an EVEN number of enclosing `not( … )` groups. `#[cfg(not(test))]`
/// marks the opposite — an item that exists everywhere BUT a test build — and
/// reading it as a marker filed ordinary functions under Tests.
fn mentions_cfg_test(args: &str) -> bool {
    let hit = |token: &str, groups: &[bool]| {
        token == "test" && groups.iter().filter(|negated| **negated).count() % 2 == 0
    };
    // One entry per open group, saying whether it is a `not( … )`.
    let mut groups: Vec<bool> = Vec::new();
    let mut token = String::new();
    for c in args.chars() {
        if c.is_alphanumeric() || c == '_' {
            token.push(c);
            continue;
        }
        if hit(&token, &groups) {
            return true;
        }
        let opens_negation = token == "not";
        token.clear();
        match c {
            '(' => groups.push(opens_negation),
            ')' => {
                groups.pop();
            }
            _ => {}
        }
    }
    hit(&token, &groups)
}

/// What makes a function an entry point: a place where execution enters the
/// project from OUTSIDE its own code — the process start, a request, a
/// command, a callback the runtime invokes — rather than a function project
/// code calls. Where a reader's "how does execution get here?" starts.
/// Tests are entries of their own kind and keep their own classification
/// ([`is_test_fn`]); a test is never an `EntryKind`.
///
/// Ordered strongest first: a `#[tokio::main] async fn main` is `Main`,
/// whatever else its attributes say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EntryKind {
    /// The program's start: `main` (in any language), and the framework
    /// mains that wrap it (`#[tokio::main]`, `#[rocket::launch]`, …).
    Main,
    /// A request handler: an HTTP route, a websocket, an RPC method, a
    /// message pattern — marked by its framework's decorator, attribute or
    /// annotation, or (Go) by its handler signature.
    Route,
    /// A command-line command or subcommand handler (`@click.command`,
    /// `@app.command`, `#[tauri::command]`, `@ShellMethod`, …).
    Command,
    /// A callback the runtime calls: a task, a scheduled job, an event
    /// listener, a cloud function, a native/FFI export.
    Handler,
}

impl EntryKind {
    /// Every kind, strongest first.
    pub const ALL: &'static [EntryKind] = &[
        EntryKind::Main,
        EntryKind::Route,
        EntryKind::Command,
        EntryKind::Handler,
    ];

    /// The stable key used on the wire and in the index cache.
    pub const fn key(self) -> &'static str {
        match self {
            EntryKind::Main => "main",
            EntryKind::Route => "route",
            EntryKind::Command => "command",
            EntryKind::Handler => "handler",
        }
    }

    /// The kind a [`key`](Self::key) names; `None` for a key this build does
    /// not know (a newer peer's), which reads as "not an entry".
    pub fn from_key(key: &str) -> Option<EntryKind> {
        EntryKind::ALL.iter().copied().find(|k| k.key() == key)
    }

    /// A short lowercase label for the UI and the model ("route", "command").
    pub const fn label(self) -> &'static str {
        match self {
            EntryKind::Main => "main",
            EntryKind::Route => "route",
            EntryKind::Command => "command",
            EntryKind::Handler => "handler",
        }
    }
}

/// Whether the function/method `name`, defined at 1-based `line1` of a file
/// (`lines`, split into lines) at project-relative `rel`, is an entry point,
/// and of which [`EntryKind`]. Pure text, like [`is_test_fn`], and for the
/// same reason: the client's index and the server's project-symbol snapshot
/// must classify identically.
///
/// What is read, per language:
/// - the name: `main` everywhere (`WinMain`/`wmain` in C and C++ too), and a
///   lone `handler`/`lambda_handler` function (the cloud-function shape);
/// - Rust: the attributes on and above the definition (`#[get("/")]`,
///   `#[tokio::main]`, `#[tauri::command]`, `#[no_mangle]`, …);
/// - Python, JavaScript, TypeScript: the decorators above it (`@app.route`,
///   `@router.get`, `@click.command`, `@shared_task`, `@Get()`, `@Cron()`,
///   …), and for TypeScript also the ones sharing its line; the Next.js
///   conventions (`pages/api/` handlers, `app/**/route.ts` method exports);
/// - Java: the annotations from the symbol's first modifier line down to the
///   line naming the method, and those directly above (`@GetMapping`,
///   `@Scheduled`, `@KafkaListener`, `@ShellMethod`, …);
/// - Go: the handler signatures on the definition line
///   (`http.ResponseWriter`, `*gin.Context`, `echo.Context`, `*fiber.Ctx`).
///
/// A test is never an entry (a `#[test] fn main` stays a test), and neither
/// is anything but a function or method.
///
/// One symbol's; for each of a file's, [`EntryPoints`] reads what is the
/// file's once.
pub fn entry_kind(
    lines: &[&str],
    line1: usize,
    name: &str,
    kind: &str,
    lang: &str,
    rel: &str,
) -> Option<EntryKind> {
    EntryPoints::new(lines, lang, rel).kind_of(line1, name, kind)
}

/// One file's functions and methods as [`entry_kind`] reads them, with what
/// is the file's own — whether a Java file imports Micronaut's HTTP
/// annotations — read once, the first time a method needs it: read again
/// for every method, a long header over many methods cost their product.
///
/// So is what its lines say: each line's attributes or annotations and the
/// run of them it ends ([`Line`]), and the decorators on and above each
/// symbol line. Read again for every symbol, the lines above one cost their
/// length for each symbol below them — tens of seconds for one file whose
/// every line starts with an attribute and holds hundreds of functions.
pub struct EntryPoints<'a> {
    lines: &'a [&'a str],
    lang: Option<Lang>,
    rel: &'a str,
    micronaut: std::cell::OnceCell<bool>,
    /// What each line says to the scan for the decorators above a
    /// definition ([`Decoration`]), read once for the file.
    decorations: std::cell::OnceCell<Vec<Decoration>>,
    /// What each line says, from the top: the lines read so far.
    read: std::cell::RefCell<Vec<Line>>,
    /// What each line read so far declares ([`Declares`]): whose its
    /// attributes, annotations or decorators are.
    declares: std::cell::RefCell<Vec<Declares<'a>>>,
    /// The strongest entry kind the decorators directly above a symbol line
    /// mark ([`decorated_above`]), by line: read once for all the symbols
    /// that start on it.
    above: std::cell::RefCell<std::collections::HashMap<usize, Option<EntryKind>>>,
    /// Go: which functions declared on a line have an HTTP handler's
    /// signature, by name, by line ([`EntryPoints::go_handlers`]).
    go: std::cell::RefCell<
        std::collections::HashMap<usize, std::collections::HashMap<&'a str, bool>>,
    >,
}

/// What one line declares, for the attributes, annotations or decorators on
/// and above it to be told whose they are when it declares several things:
/// `#[test] fn a() {} fn b() {}` makes a test of `a`, not of `b`.
#[derive(Debug, Default)]
enum Declares<'a> {
    /// Not told (a language that does not ask; a head not parsed): what is
    /// on and above it is taken for each symbol on it.
    #[default]
    Unknown,
    /// Rust: a function, by its name, is the item its attributes are for.
    RustFn(&'a str),
    /// Rust: an item that is no function (`mod`, `impl`, `struct`, …): the
    /// attributes are its, not a function's in it.
    RustOther,
    /// Java, JavaScript, TypeScript: each member named on it (`name(`),
    /// with what the annotations or decorators between the member before it
    /// and its name mark, sorted by name; and the first of them.
    Members {
        members: Box<[(&'a str, Marks)]>,
        first: Option<&'a str>,
    },
}

impl Declares<'_> {
    /// What the annotations or decorators just before `name` mark, when it
    /// is a member named on the line.
    fn member(&self, name: &str) -> Option<Marks> {
        match self {
            Declares::Members { members, .. } => members
                .binary_search_by(|(member, _)| (*member).cmp(name))
                .ok()
                .map(|at| members[at].1),
            _ => None,
        }
    }

    /// Whether what is on the line's start and above it is `name`'s: the
    /// first thing the line declares, or one that is not told.
    fn first_is(&self, name: &str) -> bool {
        match self {
            Declares::Unknown => true,
            // A raw name, `r#` or not, is the same name.
            Declares::RustFn(first) => {
                first.strip_prefix("r#").unwrap_or(first) == name.strip_prefix("r#").unwrap_or(name)
            }
            Declares::RustOther => false,
            Declares::Members { first, .. } => first.is_none_or(|first| first == name),
        }
    }
}

/// What a definition's attributes or annotations — or its name — say of it:
/// whether it is a test, and the strongest entry kind they mark it as.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Marks {
    test: bool,
    kind: Option<EntryKind>,
}

/// Most lines of attributes (or of a docblock) read above a declaration for
/// what marks it.
const MAX_ATTRIBUTE_RUN: usize = 32;

impl Marks {
    /// These, and `test` and `kind` too.
    fn and(self, test: bool, kind: Option<EntryKind>) -> Marks {
        Marks {
            test: self.test || test,
            kind: stronger(self.kind, kind),
        }
    }

    fn with(self, other: Marks) -> Marks {
        self.and(other.test, other.kind)
    }
}

/// The stronger of two entry kinds, either of them none.
fn stronger(a: Option<EntryKind>, b: Option<EntryKind>) -> Option<EntryKind> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// What one line of a Rust or Java file says of the definitions on and
/// below it.
#[derive(Debug, Clone, Copy, Default)]
struct Line {
    /// Its own attributes (Rust: the ones it starts with) or annotations
    /// (Java: all of them, modifiers coming first or not).
    own: Marks,
    /// The run of attribute or annotation lines — blank and comment lines
    /// among them — that it ends, for the definition below it; nothing for
    /// a line of code. A line declaring an item after its attributes or
    /// annotations (`#[inline] fn f() {}`, `@Override public String
    /// toString() {…}`) is code: what it carries is its item's, not the next
    /// one's. A run is the line's own and the run of the line above, so
    /// every line is read once, from the top.
    run: Marks,
}

impl<'a> EntryPoints<'a> {
    /// The file `lines`, in language `lang` (a key), at project-relative
    /// `rel`.
    pub fn new(lines: &'a [&'a str], lang: &str, rel: &'a str) -> Self {
        EntryPoints {
            lines,
            lang: Lang::from_key(lang),
            rel,
            micronaut: std::cell::OnceCell::new(),
            decorations: std::cell::OnceCell::new(),
            read: Default::default(),
            declares: Default::default(),
            above: Default::default(),
            go: Default::default(),
        }
    }

    fn decorations(&self, lang: Lang) -> &[Decoration] {
        self.decorations
            .get_or_init(|| self.lines.iter().map(|l| decoration(l, lang)).collect())
    }

    /// Whether the file imports Micronaut's HTTP annotations, read from its
    /// header only — package, imports and comments, where Java allows an
    /// import.
    fn micronaut(&self) -> bool {
        *self.micronaut.get_or_init(|| {
            java_header(self.lines).any(|l| l.starts_with("import io.micronaut.http"))
        })
    }

    /// Whether the function or method `name` at 1-based `line1` is a test
    /// (see [`is_test_fn`]).
    pub fn is_test(&self, line1: usize, name: &str) -> bool {
        self.marks(line1, name).test
    }

    /// What marks the function or method `name` at 1-based `line1`.
    fn marks(&self, line1: usize, name: &str) -> Marks {
        let Some(lang) = self.lang else {
            return Marks::default();
        };
        match lang {
            Lang::Rust | Lang::Rattle => self.rust_marks(line1, name),
            // JUnit's `@Test`, Spring's `@GetMapping`: Kotlin's and Scala's
            // annotations are Java's.
            Lang::Java | Lang::Kotlin | Lang::Scala => self.java_marks(line1, name),
            Lang::Go => Marks {
                test: name.starts_with("Test")
                    || name.starts_with("Benchmark")
                    || name.starts_with("Fuzz"),
                kind: None,
            },
            Lang::Python => Marks {
                test: name.starts_with("test") || name.starts_with("Test"),
                kind: None,
            },
            // Tests in these are calls (`it(…)`, `test(…)`, `TEST(…)`), not
            // named functions, or the language has no functions at all; their
            // decorators are read by `decorated`.
            Lang::JavaScript
            | Lang::TypeScript
            | Lang::Tsx
            | Lang::Dart
            | Lang::C
            | Lang::Cpp
            | Lang::Json
            | Lang::Bash
            | Lang::Yaml
            | Lang::Toml
            | Lang::Html
            | Lang::Css
            | Lang::Scss
            | Lang::Less
            | Lang::Vue
            | Lang::Svelte
            | Lang::Astro
            | Lang::Sql
            | Lang::Lean
            | Lang::Haskell
            | Lang::Elixir
            | Lang::Latex
            | Lang::Bibtex
            | Lang::Typst => Marks::default(),
            // PHPUnit: `testX` methods (and `@test`-annotated ones, read off
            // the docblock above).
            Lang::Php => Marks {
                test: name.starts_with("test") || self.docblock_says(line1, "@test"),
                kind: None,
            },
            // Minitest's `test_x`; RSpec's examples are blocks, not methods.
            Lang::Ruby => Marks {
                test: name.starts_with("test_"),
                kind: None,
            },
            // EUnit: `x_test()` and `x_test_()` generators.
            Lang::Erlang => Marks {
                test: name.ends_with("_test") || name.ends_with("_test_"),
                kind: None,
            },
            // A `test "name" { … }` block is a test by its keyword.
            Lang::Zig | Lang::Blood | Lang::Antt => Marks {
                test: false,
                kind: None,
            },
            Lang::CSharp => self.csharp_marks(line1, name),
            Lang::Dafny => self.dafny_marks(line1, name),
            // Foundry's `test…` and `invariant…` functions, in a test file.
            Lang::Solidity => Marks {
                test: crate::solidity::is_test(self.rel, name),
                kind: None,
            },
            // LuaUnit's `TestCart:testSum` and `test_sum` in a file that
            // loads it; busted's tests are calls (`it(…)`).
            Lang::Lua => Marks {
                test: crate::lua::is_luaunit_test(self.lines, name),
                kind: None,
            },
            // Swift Testing's `@Test`, XCTest's `test…()` methods.
            Lang::Swift => Marks {
                test: line1
                    .checked_sub(1)
                    .is_some_and(|at| crate::swift::is_test(self.lines, at, name)),
                kind: None,
            },
        }
    }

    /// What marks the Dafny method `name` at 1-based `line1`: `{:test}`
    /// between its keyword and its name, or `@Test` on the lines of
    /// attributes right above it (or before its keyword), makes it a test
    /// `dafny test` runs; `{:main}` (`@Main`) the method a program starts
    /// at in place of `Main`.
    fn dafny_marks(&self, line1: usize, name: &str) -> Marks {
        let Some(start) = line1.checked_sub(1).filter(|&i| i < self.lines.len()) else {
            return Marks::default();
        };
        let own = self.lines[start]
            .find(name)
            .map(|at| &self.lines[start][..at])
            .unwrap_or_default();
        let above = (start.saturating_sub(MAX_ATTRIBUTE_RUN)..start)
            .rev()
            .map(|i| self.lines[i].trim())
            .take_while(|l| l.starts_with('@') || l.starts_with("{:"));
        let mut marks = Marks::default();
        for text in std::iter::once(own).chain(above) {
            // An attribute's name ends at its arguments or its brace:
            // `{:testEntry}` is another's.
            let has = |attribute: &str| {
                text.match_indices(attribute).any(|(at, _)| {
                    !text[at + attribute.len()..]
                        .starts_with(|c: char| c.is_alphanumeric() || c == '_')
                })
            };
            marks.test |= has("{:test") || has("@Test");
            if has("{:main") || has("@Main") {
                marks.kind = Some(EntryKind::Main);
            }
        }
        marks
    }

    /// Whether the `/** … */` docblock right above the declaration at
    /// 1-based `line1` holds `tag` (PHPUnit's `@test`).
    fn docblock_says(&self, line1: usize, tag: &str) -> bool {
        let Some(start) = line1.checked_sub(1) else {
            return false;
        };
        (start.saturating_sub(MAX_ATTRIBUTE_RUN)..start)
            .rev()
            .map(|i| self.lines.get(i).map(|l| l.trim()).unwrap_or_default())
            .take_while(|l| l.starts_with('*') || l.starts_with("/**") || l.starts_with("#["))
            .any(|l| l.split_whitespace().any(|w| w == tag))
    }

    /// What marks the C# method `name` at 1-based `line1`: its test
    /// framework's attribute (`[Test]`, `[Fact]`, `[Theory]`,
    /// `[TestMethod]`, `[TestCase(…)]`) on the lines of attributes right
    /// above it, or before its name on its own line; an ASP.NET route
    /// (`[HttpGet]`, `[Route(…)]`) marks a route.
    fn csharp_marks(&self, line1: usize, name: &str) -> Marks {
        let Some(start) = line1.checked_sub(1).filter(|&i| i < self.lines.len()) else {
            return Marks::default();
        };
        let own = self.lines[start]
            .find(name)
            .map(|at| &self.lines[start][..at])
            .unwrap_or_default();
        let mut attributes: Vec<&str> = vec![own];
        for i in (start.saturating_sub(MAX_ATTRIBUTE_RUN)..start).rev() {
            let t = self.lines[i].trim();
            if t.starts_with('[') && t.ends_with(']') {
                attributes.push(t);
            } else {
                break;
            }
        }
        let mut marks = Marks::default();
        for text in attributes {
            for attr in text.split(['[', ']', ',']).map(str::trim) {
                let head = attr.split(['(', ' ']).next().unwrap_or_default();
                let head = head.strip_suffix("Attribute").unwrap_or(head);
                match head {
                    "Test" | "TestCase" | "TestCaseSource" | "Fact" | "Theory" | "TestMethod"
                    | "DataTestMethod" => marks.test = true,
                    "HttpGet" | "HttpPost" | "HttpPut" | "HttpDelete" | "HttpPatch" | "Route" => {
                        marks.kind = Some(EntryKind::Route)
                    }
                    _ => {}
                }
            }
        }
        marks
    }

    /// What marks the Rust function `name` at 1-based `line1`: the
    /// attributes its line starts with (`#[test] fn t() {}`), and the run of
    /// them above it — when it is the item they are for, the first its line
    /// declares.
    fn rust_marks(&self, line1: usize, name: &str) -> Marks {
        let Some(i) = line1.checked_sub(1).filter(|&i| i < self.lines.len()) else {
            return Marks::default();
        };
        let line = self.line(i);
        let ours = self.declares.borrow()[i].first_is(name);
        match ours {
            true => line.own.with(self.run_above(i)),
            false => Marks::default(),
        }
    }

    /// What marks the Java method `name` whose symbol starts at 1-based
    /// `line1` — its first modifier, annotations included: the annotations
    /// from there down to the line naming the method (bounded: a modifier
    /// run is never long), and the run of annotation lines directly above.
    fn java_marks(&self, line1: usize, name: &str) -> Marks {
        let Some(start) = line1.checked_sub(1).filter(|&i| i < self.lines.len()) else {
            return Marks::default();
        };
        // The run above is the first member's of the line it ends on.
        self.line(start);
        let ours = self.declares.borrow()[start].first_is(name);
        let mut marks = match ours {
            true => self.run_above(start),
            false => Marks::default(),
        };
        // What each line holds is read once for the file: a line visited
        // here costs nothing. On the line naming it, only the annotations
        // just before its name are its (`@Test void a() {} void b() {}`).
        for i in start..(start + 16).min(self.lines.len()) {
            let line = self.line(i);
            let own = self.declares.borrow()[i].member(name);
            match own {
                Some(own) => return marks.with(own),
                None => marks = marks.with(line.own),
            }
        }
        marks
    }

    /// The entry kind a Java annotation marks. A bare HTTP verb is a route
    /// in JAX-RS (`@GET`) and in Micronaut (`@Get`, in a file importing its
    /// HTTP annotations); elsewhere `@Delete`/`@Update` mark a Room or
    /// MyBatis DAO method, which nothing outside calls through the network.
    fn java_kind(&self, head: &str) -> Option<EntryKind> {
        let verb = HTTP_VERBS.contains(&head.to_ascii_lowercase().as_str());
        if verb && head != head.to_ascii_uppercase() && !self.micronaut() {
            return None;
        }
        marker_kind(head, Lang::Java)
    }

    /// The run ending on the line above 0-based line `i`: none above the
    /// first.
    fn run_above(&self, i: usize) -> Marks {
        i.checked_sub(1)
            .map(|up| self.line(up).run)
            .unwrap_or_default()
    }

    /// [`Line`] of 0-based line `i`, reading the lines down to it not read
    /// yet.
    fn line(&self, i: usize) -> Line {
        let mut read = self.read.borrow_mut();
        while read.len() <= i {
            let at = read.len();
            let next = self.read_line(at, &read);
            read.push(next);
            let declares = self.declares_of(self.lines[at].trim());
            self.declares.borrow_mut().push(declares);
        }
        read[i]
    }

    /// [`Line`] of 0-based line `i`, the lines above it read (`above`).
    ///
    /// Read whole, once for the file, as a scan for each symbol could not
    /// afford: a line that holds attributes only, or an item after them, is
    /// told by all of it. (One attribute is told by its start: one nested
    /// without end costs its length at every level.)
    fn read_line(&self, i: usize, above: &[Line]) -> Line {
        let line = self.lines[i];
        let t = line.trim();
        let up = || i.checked_sub(1).map(|j| above[j].run).unwrap_or_default();
        match self.lang {
            Some(Lang::Rust | Lang::Rattle) => {
                let (attrs, tail) = rust_leading_attributes(t);
                let item = holds_code(tail, "//");
                let own = attrs.into_iter().fold(Marks::default(), |marks, attr| {
                    let attr = &attr[..attr.floor_char_boundary(MAX_READ_LINE)];
                    marks.and(
                        attr_marks_test(attr),
                        marker_kind(&rust_attribute_head(attr), Lang::Rust),
                    )
                });
                let run = if t.is_empty() || t.starts_with("//") || t.starts_with("#!") {
                    up()
                } else if t.starts_with("#[") {
                    match item {
                        true => Marks::default(),
                        false => own.with(up()),
                    }
                } else if line.trim_end().ends_with(']')
                    && let Some(j) = wrapped_attribute_start(self.lines, i)
                {
                    // The last line of an attribute wrapped over several
                    // lines (`)]`, as rustfmt wraps long arguments): the run
                    // goes on from its `#[` line.
                    above[j].run
                } else {
                    Marks::default()
                };
                Line { own, run }
            }
            Some(Lang::Java) => {
                let own = t
                    .split_whitespace()
                    .filter_map(|word| word.strip_prefix('@'))
                    .fold(Marks::default(), |marks, annotation| {
                        let head = decorator_head(annotation);
                        marks.and(
                            TEST_ANNOTATIONS.contains(&head.as_str()),
                            self.java_kind(&head),
                        )
                    });
                let run = if t.is_empty() {
                    up()
                } else if t.starts_with('@')
                    && let (heads, tail) = leading_decorators(t)
                    && !holds_code(tail, "//")
                {
                    heads.iter().fold(up(), |marks, head| {
                        marks.and(
                            TEST_ANNOTATIONS.contains(&head.as_str()),
                            self.java_kind(head),
                        )
                    })
                } else {
                    Marks::default()
                };
                Line { own, run }
            }
            _ => Line::default(),
        }
    }

    /// [`Declares`] of a line of the file, trimmed.
    fn declares_of(&self, t: &'a str) -> Declares<'a> {
        match self.lang {
            Some(Lang::Rust | Lang::Rattle) => rust_item(rust_leading_attributes(t).1),
            Some(Lang::Java) => members(t, |head| {
                Marks::default().and(TEST_ANNOTATIONS.contains(&head), self.java_kind(head))
            }),
            Some(lang @ (Lang::JavaScript | Lang::TypeScript | Lang::Tsx)) => members(t, |head| {
                Marks::default().and(false, marker_kind(head, lang))
            }),
            _ => Declares::Unknown,
        }
    }

    /// The strongest entry kind the decorators of the symbol `name` at
    /// 1-based `line1` mark (Python, JavaScript, TypeScript): those directly
    /// above it — when it is the first its line declares — and, in
    /// JavaScript and TypeScript, those on its own line and the lines down
    /// to its name.
    fn decorated(&self, line1: usize, name: &str, lang: Lang) -> Option<EntryKind> {
        let i = line1.checked_sub(1).filter(|&i| i < self.lines.len())?;
        self.line(i);
        let ours = self.declares.borrow()[i].first_is(name);
        let mut kind = match ours {
            true => self.decorated_above(line1, lang),
            false => None,
        };
        if matches!(lang, Lang::JavaScript | Lang::TypeScript | Lang::Tsx) {
            // JavaScript's grammar puts a method's decorators INSIDE its
            // definition (TypeScript's makes them siblings), so there the
            // definition starts at its first decorator: read down through the
            // decorator-only lines to the one that names the method, where
            // the decorators just before its name are its.
            for (j, &line) in self.decorations(lang).iter().enumerate().skip(i).take(16) {
                self.line(j);
                let own = self.declares.borrow()[j].member(name);
                if let Some(own) = own {
                    return stronger(kind, own.kind);
                }
                // Through decorator-only and comment lines, to the line of
                // code its name is on — one not told by its name
                // (`[Symbol.iterator]() {}`) has the decorators it starts
                // with, when it declares no other member first.
                if line.blank || !(line.only || line.skipped) {
                    if self.declares.borrow()[j].first_is(name) {
                        kind = stronger(kind, line.kind);
                    }
                    break;
                }
                kind = stronger(kind, line.kind);
            }
        }
        kind
    }

    /// [`decorated_above`] the symbol line `line1`, read once for all the
    /// symbols that start on it.
    fn decorated_above(&self, line1: usize, lang: Lang) -> Option<EntryKind> {
        if let Some(&kind) = self.above.borrow().get(&line1) {
            return kind;
        }
        let kind = decorated_above(self.decorations(lang), line1);
        self.above.borrow_mut().insert(line1, kind);
        kind
    }

    /// Whether the Go function `name` at 1-based `line1` has an HTTP
    /// handler's signature ([`EntryPoints::go_handlers`]).
    fn go_handler(&self, line1: usize, name: &str) -> bool {
        let Some(i) = line1.checked_sub(1).filter(|&i| i < self.lines.len()) else {
            return false;
        };
        if !self.go.borrow().contains_key(&i) {
            let handlers = self.go_handlers(i);
            self.go.borrow_mut().insert(i, handlers);
        }
        self.go.borrow()[&i].get(name).copied().unwrap_or(false)
    }

    /// Whether each Go function declared on 0-based line `i` has an HTTP
    /// handler's signature, by name (the first one declaring it), read once
    /// for all the symbols on the line: each from its `func` to its own `{`,
    /// or the `;` that ends one without a body — the last running on over
    /// the next lines when its parameter list does. A function's symbol is
    /// its declaration, `func` and name on its first line: one past what is
    /// read of the line is not told.
    fn go_handlers(&self, i: usize) -> std::collections::HashMap<&'a str, bool> {
        let text: &'a str = readable(self.lines[i]);
        let b = text.as_bytes();
        let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80;
        let space = |mut at: usize| {
            while b.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            at
        };
        let mut found = std::collections::HashMap::new();
        // Every byte is looked at a bounded number of times: each step goes
        // on past what it read.
        let mut from = 0;
        while let Some(at) = text[from..].find("func").map(|at| from + at) {
            from = at + 4;
            if at.checked_sub(1).is_some_and(|p| word(b[p]))
                || b.get(from).is_some_and(|&c| word(c))
            {
                continue;
            }
            let mut name = space(from);
            if b.get(name) == Some(&b'(') {
                // A method's receiver — or a function literal's parameters.
                let Some(close) = group_end(b, name) else {
                    break; // the rest of the line is in it
                };
                name = space(close);
            }
            let end = (name..b.len()).find(|&k| !word(b[k])).unwrap_or(b.len());
            from = from.max(end);
            if end == name || !matches!(b.get(space(end)), Some(b'(' | b'[')) {
                continue; // a literal, or no function
            }
            let declaration = &text[at..];
            let handler = match go_declaration_end(declaration) {
                Some(len) => {
                    from = at + len;
                    go_handler_signature(&declaration[..len])
                }
                None => {
                    from = b.len();
                    let mut signature = declaration.to_string();
                    for (_, t) in read_down(self.lines, i + 1, 3) {
                        if go_declaration_end(&signature).is_some() {
                            break;
                        }
                        signature.push(' ');
                        signature.push_str(t);
                    }
                    if let Some(len) = go_declaration_end(&signature) {
                        signature.truncate(len);
                    }
                    go_handler_signature(&signature)
                }
            };
            found.entry(&text[name..end]).or_insert(handler);
        }
        found
    }

    /// [`entry_kind`] of the symbol `name` of kind `kind` at 1-based
    /// `line1`.
    pub fn kind_of(&self, line1: usize, name: &str, kind: &str) -> Option<EntryKind> {
        let rel = self.rel;
        if !matches!(kind, "function" | "method") {
            return None;
        }
        let lang = self.lang?;
        // Rust's attributes and Java's annotations: what marks it a test
        // marks its kind too.
        let marks = self.marks(line1, name);
        if marks.test {
            return None;
        }
        let mut found: Option<EntryKind> = marks.kind;
        let mut mark = |k: EntryKind| {
            if found.is_none_or(|f| k < f) {
                found = Some(k);
            }
        };
        if name == "main"
            || (matches!(lang, Lang::C | Lang::Cpp) && matches!(name, "WinMain" | "wmain"))
        {
            mark(EntryKind::Main);
        }
        match lang {
            Lang::Rust | Lang::Rattle | Lang::Java | Lang::Kotlin | Lang::Scala => {}
            Lang::Python => {
                if let Some(k) = self.decorated(line1, name, lang) {
                    mark(k);
                }
                if kind == "function" && matches!(name, "handler" | "lambda_handler") {
                    mark(EntryKind::Handler);
                }
            }
            Lang::JavaScript | Lang::TypeScript | Lang::Tsx => {
                if let Some(k) = self.decorated(line1, name, lang) {
                    mark(k);
                }
                let path = rel.replace('\\', "/");
                let in_pages_api = path.starts_with("pages/api/") || path.contains("/pages/api/");
                let is_route_file = path.rsplit('/').next().is_some_and(|f| {
                    matches!(f, "route.ts" | "route.js" | "route.tsx" | "route.jsx")
                }) && (path.starts_with("app/") || path.contains("/app/"));
                let nextjs_route = (in_pages_api && matches!(name, "handler" | "default"))
                    || (is_route_file
                        && matches!(
                            name,
                            "GET" | "POST" | "PUT" | "DELETE" | "PATCH" | "HEAD" | "OPTIONS"
                        ));
                if nextjs_route {
                    mark(EntryKind::Route);
                } else if kind == "function" && name == "handler" {
                    mark(EntryKind::Handler);
                }
            }
            Lang::Go => {
                if self.go_handler(line1, name) {
                    mark(EntryKind::Route);
                } else if kind == "function"
                    && matches!(name, "handler" | "Handler" | "HandleRequest")
                {
                    mark(EntryKind::Handler);
                }
            }
            Lang::CSharp => {
                if name == "Main" {
                    mark(EntryKind::Main);
                }
            }
            Lang::Dart
            | Lang::C
            | Lang::Cpp
            | Lang::Zig
            | Lang::Php
            | Lang::Ruby
            | Lang::Erlang
            | Lang::Haskell
            | Lang::Json
            | Lang::Bash
            | Lang::Yaml
            | Lang::Toml
            | Lang::Html
            | Lang::Css
            | Lang::Scss
            | Lang::Less
            | Lang::Vue
            | Lang::Svelte
            | Lang::Astro
            | Lang::Sql
            | Lang::Lean
            | Lang::Elixir
            | Lang::Blood
            | Lang::Antt
            | Lang::Lua => {}
            // A Dafny program starts at `Main`.
            Lang::Dafny => {
                if name == "Main" {
                    mark(EntryKind::Main);
                }
            }
            // A contract's `public` and `external` functions are what a
            // transaction calls, `receive` and `fallback` what a payment
            // runs ([`crate::solidity::entry_kind`]).
            Lang::Solidity => {
                if let Some(k) = crate::solidity::entry_kind(self.lines, self.rel, line1, name) {
                    mark(k);
                }
            }
            Lang::Swift | Lang::Latex | Lang::Bibtex | Lang::Typst => {}
        }
        found
    }
}

/// Lines a wrapped attribute may span: past that, a `]` line is code.
const MAX_WRAPPED_ATTRIBUTE_LINES: usize = 12;

/// The HTTP methods, as bare annotation or decorator names.
const HTTP_VERBS: &[&str] = &["get", "post", "put", "delete", "patch", "head", "options"];

/// Whether a Go function's signature (its `func` line, and the lines its
/// parameter list runs over) is an HTTP handler's: `net/http`'s
/// `(http.ResponseWriter, *http.Request)`, or a single gin, echo or fiber
/// context — taken alone and returning nothing (gin) or an `error` (echo,
/// fiber), so a helper that also takes a context is not one. Read up to the
/// function's own `{`: the next function's signature is no part of it.
fn go_handler_signature(signature: &str) -> bool {
    let Some(rest) = signature.trim_start().strip_prefix("func") else {
        return false;
    };
    let chars: Vec<char> = rest.chars().collect();
    let mut i = 0;
    let skip_ws = |i: &mut usize| {
        while *i < chars.len() && chars[*i].is_whitespace() {
            *i += 1;
        }
    };
    // The balanced group opening at `i`, as text; `i` moves past it.
    let group = |i: &mut usize, open: char, close: char| -> Option<String> {
        if chars.get(*i) != Some(&open) {
            return None;
        }
        let start = *i + 1;
        let mut depth = 0i32;
        while *i < chars.len() {
            match chars[*i] {
                c if c == open => depth += 1,
                c if c == close => {
                    depth -= 1;
                    if depth == 0 {
                        *i += 1;
                        return Some(chars[start..*i - 1].iter().collect());
                    }
                }
                _ => {}
            }
            *i += 1;
        }
        None
    };
    skip_ws(&mut i);
    // A method's receiver.
    if chars.get(i) == Some(&'(') {
        group(&mut i, '(', ')');
        skip_ws(&mut i);
    }
    while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
        i += 1;
    }
    // Go allows a space before either list; gofmt takes it out.
    skip_ws(&mut i);
    if chars.get(i) == Some(&'[') {
        group(&mut i, '[', ']');
        skip_ws(&mut i);
    }
    let Some(params) = group(&mut i, '(', ')') else {
        return false;
    };
    let results: String = chars[i..]
        .iter()
        .take_while(|&&c| c != '{')
        .collect::<String>()
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .trim()
        .to_string();
    if params.contains("http.ResponseWriter") && params.contains("*http.Request") {
        return true;
    }
    let one: Vec<&str> = params.split(',').map(str::trim).collect();
    let [param] = one.as_slice() else {
        return false;
    };
    let ty = param.split_whitespace().last().unwrap_or("");
    match ty {
        "*gin.Context" => results.is_empty(),
        "echo.Context" | "*fiber.Ctx" => results == "error",
        _ => false,
    }
}

/// The attributes a line of Rust starts with — each one's text inside its
/// `#[…]`, or to the end of the line for one that does not close on it (it is
/// wrapped over the lines below) — and what follows them on the line: an
/// item (`#[inline] fn f() {}`) when it holds code ([`holds_code`]). Such a
/// line is that item's: its attributes are not the next one's.
fn rust_leading_attributes(t: &str) -> (Vec<&str>, &str) {
    let mut attrs = Vec::new();
    let mut rest = t.trim_start();
    while let Some(after) = rest.strip_prefix("#[") {
        let Some(close) = closing_bracket(after) else {
            attrs.push(after);
            return (attrs, "");
        };
        attrs.push(&after[..close]);
        rest = after[close + 1..].trim_start();
    }
    (attrs, rest)
}

/// What the Rust `item` — a line's text after its attributes — declares
/// first ([`Declares`]): past its visibility and qualifiers (`pub(crate)`,
/// `async`, `const`, `unsafe`, `extern "C"`), a function by its name, or
/// another item. Nothing or anything else is not told.
fn rust_item(item: &str) -> Declares<'_> {
    let word = |rest: &str| -> usize {
        rest.find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len())
    };
    let mut rest = item.trim_start();
    if let Some(after) = rest.strip_prefix("pub") {
        if let Some(inner) = after.strip_prefix('(') {
            let Some(close) = inner.find(')') else {
                return Declares::Unknown;
            };
            rest = inner[close + 1..].trim_start();
        } else if after.starts_with(char::is_whitespace) {
            rest = after.trim_start();
        }
    }
    loop {
        let end = word(rest);
        let (head, after) = (&rest[..end], rest[end..].trim_start());
        match head {
            "async" | "unsafe" | "default" | "safe" | "auto" => rest = after,
            "extern" => {
                // `extern "C" fn`, `extern fn` — or `extern crate`.
                rest = match after.strip_prefix('"') {
                    Some(abi) => match abi.find('"') {
                        Some(close) => abi[close + 1..].trim_start(),
                        None => return Declares::Unknown,
                    },
                    None => after,
                };
                // An `extern` block: its functions' own attributes are in it.
                if rest.starts_with('{') {
                    return Declares::RustOther;
                }
            }
            // `const fn` — or a constant.
            "const" if matches!(&after[..word(after)], "fn" | "unsafe" | "async" | "extern") => {
                rest = after;
            }
            "fn" => {
                // A raw name is its symbol's with its `r#` (`fn r#type`).
                let raw = if after.starts_with("r#") { 2 } else { 0 };
                let name = &after[..raw + word(&after[raw..])];
                return match name.len() == raw {
                    true => Declares::Unknown,
                    false => Declares::RustFn(name),
                };
            }
            "mod" | "struct" | "enum" | "union" | "trait" | "impl" | "type" | "static"
            | "const" | "use" | "crate" | "macro_rules" => return Declares::RustOther,
            _ => return Declares::Unknown,
        }
    }
}

/// The members `t`, a trimmed line of Java, JavaScript or TypeScript, names
/// ([`Declares::Members`]): each identifier right before a `(` — calls too,
/// as a line's members are told apart by name, not declared from — an
/// annotation's or decorator's own name aside, with what `marks` says of
/// the heads of the annotations or decorators between the member before it
/// and its name. Strings, comments and an annotation's argument list are
/// passed over.
fn members<'a>(t: &'a str, marks: impl Fn(&str) -> Marks) -> Declares<'a> {
    let b = t.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 0x80;
    let mut found: Vec<(&str, Marks)> = Vec::new();
    let mut pending = Marks::default();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' | b'`' => i = past_literal(b, i),
            b'/' if b.get(i + 1) == Some(&b'/') => break,
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i = t[i + 2..].find("*/").map_or(b.len(), |end| i + 2 + end + 2);
            }
            b'@' => {
                let start = i + 1;
                let mut j = start;
                while j < b.len() && (ident(b[j]) || b[j] == b'.') {
                    j += 1;
                }
                pending = pending.with(marks(&decorator_head(&t[start..j])));
                if b.get(j) == Some(&b'(') {
                    j = past_parens(b, j);
                }
                i = j;
            }
            // A JavaScript private name's `#` is part of it (`#run(`).
            c if ident(c) || c == b'#' => {
                let start = i;
                i += 1;
                while i < b.len() && ident(b[i]) {
                    i += 1;
                }
                if b.get(i) == Some(&b'(') && !b[start].is_ascii_digit() {
                    found.push((&t[start..i], std::mem::take(&mut pending)));
                }
            }
            _ => i += 1,
        }
    }
    let first = found.first().map(|&(name, _)| name);
    // The first naming of each, in line order.
    found.sort_by(|a, b| a.0.cmp(b.0));
    found.dedup_by(|later, earlier| later.0 == earlier.0);
    Declares::Members {
        members: found.into_boxed_slice(),
        first,
    }
}

/// Past the string or char literal opening at `b[at]`, escapes and all.
fn past_literal(b: &[u8], at: usize) -> usize {
    let quote = b[at];
    let mut i = at + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            c if c == quote => return i + 1,
            _ => i += 1,
        }
    }
    b.len()
}

/// Past the argument list opening at `b[at]` (`(`), nested ones and
/// literals in it included.
fn past_parens(b: &[u8], at: usize) -> usize {
    let mut depth = 0usize;
    let mut i = at;
    while i < b.len() {
        match b[i] {
            b'"' | b'\'' | b'`' => {
                i = past_literal(b, i);
                continue;
            }
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    b.len()
}

/// Where the Go declaration `text` starts with ends on its line: past its
/// body's `{`, or at the `;` that ends one without a body — outside the
/// parameter and type parameter lists, which may hold either (`func(…)`,
/// `interface{…}`).
fn go_declaration_end(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (at, c) in text.bytes().enumerate() {
        match c {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth = depth.saturating_sub(1),
            b'{' if depth == 0 => return Some(at + 1),
            b';' if depth == 0 => return Some(at),
            _ => {}
        }
    }
    None
}

/// Past the parameter list opening at `b[at]` (`(`), lists and type
/// parameter lists nested in it included; `None` when it does not close.
fn group_end(b: &[u8], at: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &c) in b.iter().enumerate().skip(at) {
        match c {
            b'(' | b'[' => depth += 1,
            b')' | b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// Where the `]` closing an attribute is in `after`, its text after `#[`:
/// brackets nest, and those in its string, char and byte literals
/// (`#[test_case(']')]`) do not count.
fn closing_bracket(after: &str) -> Option<usize> {
    let bytes = after.as_bytes();
    let mut depth = 1usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'\'' => {
                if let Some(len) = char_literal_len(&after[i..]) {
                    i += len;
                    continue;
                }
            }
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The length of the char literal `s` starts with (`'x'`, `'\''`,
/// `'\u{1F600}'`), or `None` when its `'` starts a lifetime (`'a`).
fn char_literal_len(s: &str) -> Option<usize> {
    let body = s.strip_prefix('\'')?;
    let mut chars = body.char_indices();
    let (_, first) = chars.next()?;
    let close = match first {
        // An escape: to the quote that ends it, past the escaped char.
        '\\' => chars.skip(1).take(10).find(|&(_, c)| c == '\'')?.0,
        _ => match chars.next()? {
            (at, '\'') => at,
            _ => return None,
        },
    };
    Some(close + 2)
}

/// Whether `tail`, what follows a line's attributes or decorators, holds
/// code: anything but comments — `/* … */` ones, and one to the end of the
/// line opened by `line_comment` (`//`; `#` in Python).
fn holds_code(tail: &str, line_comment: &str) -> bool {
    let mut rest = tail.trim_start();
    loop {
        if rest.is_empty() || rest.starts_with(line_comment) {
            return false;
        }
        let Some(inner) = rest.strip_prefix("/*") else {
            return true;
        };
        match inner.find("*/") {
            Some(end) => rest = inner[end + 2..].trim_start(),
            // A comment the line does not close.
            None => return false,
        }
    }
}

/// Whether `t`, a trimmed line, holds attributes (`#[derive(Debug)]`) or
/// annotations and decorators (`@Override`) and nothing after them: no item
/// declared on their line.
pub(crate) fn only_attributes(t: &str) -> bool {
    if t.starts_with("#[") {
        return !holds_code(rust_leading_attributes(t).1, "//");
    }
    t.starts_with('@') && !holds_code(leading_decorators(t).1, "//")
}

/// `a::b(c)` → `b`: the last path segment of an attribute (its text after
/// `#[`). String literals are blanked first so nothing inside one is read as
/// a path.
fn rust_attribute_head(attr: &str) -> String {
    let attr = crate::highlight::without_string_literals(attr, &['"']);
    let path = attr
        .split(['(', '=', ']', ' ', '\t'])
        .next()
        .unwrap_or_default()
        .trim();
    path.rsplit("::").next().unwrap_or(path).to_string()
}

/// The `#[` line of the attribute whose last line (`)]`, as rustfmt wraps
/// long arguments) is 0-based line `i`.
fn wrapped_attribute_start(lines: &[&str], i: usize) -> Option<usize> {
    (i.saturating_sub(MAX_WRAPPED_ATTRIBUTE_LINES)..i)
        .rev()
        .find(|&j| lines[j].trim_start().starts_with("#["))
}

/// The header of a Java file, trimmed: its lines up to the first that is not
/// blank, a comment (a block comment's every line), `package` or `import`.
fn java_header<'a>(lines: &'a [&'a str]) -> impl Iterator<Item = &'a str> + 'a {
    let mut in_comment = false;
    lines.iter().map(|l| l.trim_start()).take_while(move |l| {
        if in_comment {
            in_comment = !l.contains("*/");
            return true;
        }
        if l.starts_with("/*") {
            in_comment = !l.contains("*/");
            return true;
        }
        l.is_empty() || l.starts_with("//") || l.starts_with("import ") || l.starts_with("package ")
    })
}

/// Longest part of a line a scan for one symbol reads (a Go signature),
/// and of one attribute told for its marks: no person writes a longer one,
/// and a line read for each of the symbols it holds — a whole minified file
/// of them — cost its length per symbol. What each line holds as a whole is
/// read once for the file ([`EntryPoints`]).
const MAX_READ_LINE: usize = 4096;

/// `line`, trimmed, as far as a scan reads it: its first [`MAX_READ_LINE`]
/// bytes.
fn readable(line: &str) -> &str {
    line[..line.floor_char_boundary(MAX_READ_LINE)].trim()
}

/// Most bytes the scans below a definition's first line read, all its lines
/// together (for its own decorators, annotations or signature): read for
/// each symbol, the lines a scan went through cost their length for every
/// one.
const MAX_READ_BELOW: usize = 4 * MAX_READ_LINE;

/// The lines from 0-based `from` down, at most `most` of them and
/// [`MAX_READ_BELOW`] bytes, each as far as it is read ([`readable`]), with
/// its index.
fn read_down<'l>(
    lines: &'l [&'l str],
    from: usize,
    most: usize,
) -> impl Iterator<Item = (usize, &'l str)> + 'l {
    let mut budget = MAX_READ_BELOW;
    lines
        .iter()
        .enumerate()
        .skip(from)
        .take(most)
        .map_while(move |(i, line)| {
            if budget == 0 {
                return None;
            }
            budget = budget.saturating_sub(line.len().min(MAX_READ_LINE));
            Some((i, readable(line)))
        })
}

/// Most lines a scan above a definition for its decorators looks through.
/// Blank lines, comments and a decorator's argument list span some lines,
/// never more than this: past it, a `)` the count misread (one in a comment)
/// carried the scan through code to the top of the file.
const MAX_LINES_ABOVE: usize = 1000;

/// What one line of a Python, JavaScript or TypeScript file says to the
/// scan for the decorators above a definition ([`decorated_above`]).
#[derive(Debug, Clone, Copy)]
struct Decoration {
    /// Blank.
    blank: bool,
    /// Blank, or a comment: passed over.
    skipped: bool,
    /// It starts with a decorator.
    decorator: bool,
    /// Decorators and nothing else, comments aside: a line that declares a
    /// member after its decorators (`@Post() create() {}`) is that member's.
    only: bool,
    /// The strongest entry kind the decorators it starts with mark.
    kind: Option<EntryKind>,
    /// The kind its first one marks: a line inside another decorator's
    /// argument list is read for that one only.
    first: Option<EntryKind>,
    /// Its [`paren_balance`].
    balance: i64,
}

/// [`Decoration`] of `line`, in language `lang` — read whole, once for the
/// file: whether a line holds decorators only is told by all of it.
fn decoration(line: &str, lang: Lang) -> Decoration {
    let t = line.trim();
    // `#` opens a comment in Python only: in JavaScript it names a private
    // member, which is code.
    let comment = if lang == Lang::Python { "#" } else { "//" };
    // Blank, or comments only (`// …`, `/* … */`).
    let skipped = !holds_code(t, comment);
    let decorator = !skipped && t.starts_with('@');
    let (heads, tail) = match decorator {
        true => leading_decorators(t),
        false => (Vec::new(), ""),
    };
    let only = decorator && !holds_code(tail, comment);
    Decoration {
        blank: t.is_empty(),
        skipped,
        decorator,
        only,
        kind: heads.iter().filter_map(|h| marker_kind(h, lang)).min(),
        first: heads.first().and_then(|h| marker_kind(h, lang)),
        balance: paren_balance(line),
    }
}

/// The strongest entry kind the decorators in the run directly above
/// `line1` mark, `lines` the file's [`Decoration`]s: blank and comment lines
/// passed over, stopping at the first other line. A decorator whose argument
/// list runs over several lines is read whole (the lines below its `@` line
/// are its continuation while they close more parentheses than they open);
/// a line that declares a member after its decorators ends the run.
///
/// Each line read once for the file, each visit here costs nothing: read
/// again for every symbol, a file of decorator lines cost each line's
/// length for every symbol under it — twenty seconds for one file.
fn decorated_above(lines: &[Decoration], line1: usize) -> Option<EntryKind> {
    if line1 == 0 || line1 > lines.len() {
        return None;
    }
    let mut kind = None;
    // Parentheses closed on lines below the `@` line that opened them.
    let mut pending: i64 = 0;
    let mut i = line1 - 1;
    let floor = i.saturating_sub(MAX_LINES_ABOVE);
    while i > floor {
        i -= 1;
        let line = lines[i];
        if line.skipped {
            continue;
        }
        if line.decorator {
            if pending > 0 {
                pending = (pending + line.balance).max(0);
                kind = stronger(kind, line.first);
                continue;
            }
            if !line.only {
                break;
            }
            kind = stronger(kind, line.kind);
            continue;
        }
        if pending + line.balance > 0 {
            pending += line.balance;
            continue;
        }
        break;
    }
    kind
}

/// How many more parentheses `line` closes than it opens, outside its string
/// literals (`"…"`, `'…'`, with `\` escapes).
fn paren_balance(line: &str) -> i64 {
    let mut balance = 0i64;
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
                }
            }
            None => match c {
                '"' | '\'' => quote = Some(c),
                ')' => balance += 1,
                '(' => balance -= 1,
                _ => {}
            },
        }
    }
    balance
}

/// The decorators at the START of a line (`@Get() findAll() {`), for the
/// TypeScript style that keeps a decorator on the method's own line, and
/// what follows them on the line (empty when the line is decorators only).
fn leading_decorators(line: &str) -> (Vec<String>, &str) {
    let mut heads = Vec::new();
    let mut rest = line.trim_start();
    while let Some(after) = rest.strip_prefix('@') {
        heads.push(decorator_head(after));
        // Past this decorator's name and its argument list, if any.
        let name_end = after
            .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.' || c == '$'))
            .unwrap_or(after.len());
        let mut cut = name_end;
        if after[name_end..].starts_with('(') {
            let mut depth = 0usize;
            for (i, c) in after[name_end..].char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            cut = name_end + i + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if cut == name_end {
                return (heads, ""); // an unclosed argument list: the line is the decorator's
            }
        }
        rest = after[cut..].trim_start();
    }
    (heads, rest)
}

/// `a.b.c(d)` → `c`: the last dotted segment of a decorator's name, before
/// its arguments.
fn decorator_head(rest: &str) -> String {
    let name = rest
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.' || c == '$'))
        .next()
        .unwrap_or("");
    name.rsplit('.').next().unwrap_or(name).to_string()
}

/// The entry kind a decorator/attribute/annotation head marks, by its name
/// alone, case-insensitively (`Get` in NestJS, `get` in FastAPI and Rocket).
/// Framework-neutral on purpose: the names below are the ones the common web,
/// CLI, task and FFI frameworks use, and a name no framework uses that way is
/// simply not here.
fn marker_kind(head: &str, lang: Lang) -> Option<EntryKind> {
    const MAIN: &[&str] = &["main", "launch"];
    const ROUTE: &[&str] = &[
        "get",
        "post",
        "put",
        "delete",
        "patch",
        "head",
        "options",
        "all",
        "route",
        "api_route",
        "websocket",
        "ws",
        "handler",
        "debug_handler",
        "getmapping",
        "postmapping",
        "putmapping",
        "deletemapping",
        "patchmapping",
        "requestmapping",
        "messagemapping",
        "messagepattern",
        "eventpattern",
        "subscribemessage",
        "grpcmethod",
        "query",
        "update",
    ];
    const COMMAND: &[&str] = &[
        "command",
        "group",
        "subcommand",
        "shellmethod",
        "slash_command",
        "hybrid_command",
    ];
    const HANDLER: &[&str] = &[
        "task",
        "shared_task",
        "periodic_task",
        "flow",
        "dag",
        "on",
        "on_event",
        "listener",
        "event",
        "receiver",
        "message_handler",
        "callback",
        "cron",
        "interval",
        "timeout",
        "process",
        "scheduled",
        "scheduled_job",
        "eventlistener",
        "kafkalistener",
        "rabbitlistener",
        "jmslistener",
        "sqslistener",
        "http",
        "function_name",
        "errorhandler",
        "exception_handler",
        "before_request",
        "after_request",
        "no_mangle",
        "wasm_bindgen",
        "pyfunction",
        "pymodule",
        "export_name",
        "init",
        "pre_upgrade",
        "post_upgrade",
    ];
    let head = head.to_ascii_lowercase();
    let head = head.as_str();
    // An Internet Computer canister's `#[query]`/`#[update]`/`#[init]` (and
    // a GraphQL resolver's `@Query()` in TypeScript): in Java and Python the
    // same names mark database methods (Spring Data and Room's `@Query`,
    // `@Update`) and initialisers, which are no entry points.
    if matches!(lang, Lang::Java | Lang::Python)
        && matches!(
            head,
            "query" | "update" | "init" | "pre_upgrade" | "post_upgrade"
        )
    {
        return None;
    }
    if MAIN.contains(&head) {
        Some(EntryKind::Main)
    } else if ROUTE.contains(&head) {
        Some(EntryKind::Route)
    } else if COMMAND.contains(&head) {
        Some(EntryKind::Command)
    } else if HANDLER.contains(&head) {
        Some(EntryKind::Handler)
    } else {
        None
    }
}

#[cfg(test)]
mod entry_tests {
    use super::*;

    fn kind_of(src: &str, line1: usize, name: &str, lang: &str) -> Option<EntryKind> {
        let lines: Vec<&str> = src.lines().collect();
        entry_kind(&lines, line1, name, "function", lang, "src/x")
    }

    #[test]
    fn main_is_an_entry_in_every_language_and_the_strongest_kind() {
        for lang in [
            "rust",
            "python",
            "go",
            "dart",
            "c",
            "cpp",
            "java",
            "javascript",
            "zig",
            "blood",
        ] {
            assert_eq!(
                kind_of("main() {}\n", 1, "main", lang),
                Some(EntryKind::Main),
                "{lang}"
            );
        }
        assert_eq!(
            kind_of("int WinMain() {}\n", 1, "WinMain", "cpp"),
            Some(EntryKind::Main)
        );
        assert_eq!(kind_of("int WinMain() {}\n", 1, "WinMain", "python"), None);
        // A framework main keeps its rank whatever else is on it.
        let src = "#[tokio::main]\n#[tracing::instrument]\nasync fn main() {}\n";
        assert_eq!(kind_of(src, 3, "main", "rust"), Some(EntryKind::Main));
        let src = "#[rocket::launch]\nfn rocket() -> _ {}\n";
        assert_eq!(kind_of(src, 2, "rocket", "rust"), Some(EntryKind::Main));
    }

    #[test]
    fn only_functions_and_methods_and_never_tests() {
        let lines = ["fn main() {}"];
        assert_eq!(
            entry_kind(&lines, 1, "main", "struct", "rust", "a.rs"),
            None
        );
        assert_eq!(
            entry_kind(&lines, 1, "main", "function", "unknown-lang", "a.rs"),
            None
        );
        let src = "#[test]\nfn main() {}\n";
        assert_eq!(kind_of(src, 2, "main", "rust"), None);
        assert_eq!(
            kind_of("def test_main(): pass\n", 1, "test_main", "python"),
            None
        );
        assert_eq!(
            kind_of(
                "func TestHandler(t *testing.T) {}\n",
                1,
                "TestHandler",
                "go"
            ),
            None
        );
    }

    #[test]
    fn rust_attributes_mark_routes_commands_and_handlers() {
        let src = "#[get(\"/users/<id>\")]\nfn user(id: u32) {}\n\
                   #[actix_web::post(\"/x\")]\nasync fn create() {}\n\
                   #[tauri::command]\nfn greet() {}\n\
                   #[no_mangle]\npub extern \"C\" fn plugin_init() {}\n\
                   #[derive(Debug)]\n#[inline]\nfn plain() {}\n\
                   // a comment between\n#[handler]\n\nfn poem_handler() {}\n\
                   #[cfg(feature = \"route\")]\nfn gated() {}\n";
        assert_eq!(kind_of(src, 2, "user", "rust"), Some(EntryKind::Route));
        assert_eq!(kind_of(src, 4, "create", "rust"), Some(EntryKind::Route));
        assert_eq!(kind_of(src, 6, "greet", "rust"), Some(EntryKind::Command));
        assert_eq!(
            kind_of(src, 8, "plugin_init", "rust"),
            Some(EntryKind::Handler)
        );
        assert_eq!(kind_of(src, 11, "plain", "rust"), None);
        assert_eq!(
            kind_of(src, 15, "poem_handler", "rust"),
            Some(EntryKind::Route)
        );
        // A string literal naming a marker is not a marker.
        assert_eq!(kind_of(src, 17, "gated", "rust"), None);
    }

    #[test]
    fn python_decorators_and_the_cloud_function_name() {
        let src = "@app.route(\"/\")\ndef index(): pass\n\
                   @router.get(\"/items\", response_model=Item)\nasync def items(): pass\n\
                   @cli.command()\n@click.option(\"--n\")\ndef sync(n): pass\n\
                   @shared_task\ndef send_mail(): pass\n\
                   @property\ndef size(self): pass\n\
                   def lambda_handler(event, context): pass\n\
                   @bot.event\nasync def on_message(m): pass\n\
                   @app.on_event(\"startup\")\ndef boot(): pass\n\
                   @pytest.fixture\ndef db(): pass\n";
        assert_eq!(kind_of(src, 2, "index", "python"), Some(EntryKind::Route));
        assert_eq!(kind_of(src, 4, "items", "python"), Some(EntryKind::Route));
        assert_eq!(kind_of(src, 7, "sync", "python"), Some(EntryKind::Command));
        assert_eq!(
            kind_of(src, 9, "send_mail", "python"),
            Some(EntryKind::Handler)
        );
        assert_eq!(kind_of(src, 11, "size", "python"), None);
        assert_eq!(
            kind_of(src, 12, "lambda_handler", "python"),
            Some(EntryKind::Handler)
        );
        assert_eq!(
            kind_of(src, 14, "on_message", "python"),
            Some(EntryKind::Handler)
        );
        assert_eq!(kind_of(src, 16, "boot", "python"), Some(EntryKind::Handler));
        assert_eq!(kind_of(src, 18, "db", "python"), None);
        // A decorator whose arguments span lines is read whole; a call that
        // happens to end above a def is not one.
        let src = "@app.route(\n    \"/multi\",\n    methods=[\"GET\", \"POST\"],\n)\n\
                   def multi(): pass\n\nx = call(1,\n    2)\ndef after_call(): pass\n";
        assert_eq!(kind_of(src, 5, "multi", "python"), Some(EntryKind::Route));
        assert_eq!(kind_of(src, 9, "after_call", "python"), None);
        // A method named handler is not the cloud-function shape.
        let lines: Vec<&str> = src.lines().collect();
        assert_eq!(
            entry_kind(&lines, 12, "lambda_handler", "method", "python", "x.py"),
            None
        );
    }

    #[test]
    fn typescript_decorators_on_their_own_line_or_the_methods_and_nextjs_files() {
        let src = "@Controller('cats')\nexport class Cats {\n  @Get()\n  findAll() {}\n\
                   @Post(':id') create() {}\n  @Cron('* * * * *') tick() {}\n\
                   @Injectable() helper() {}\n}\n";
        let lines: Vec<&str> = src.lines().collect();
        let of = |line1: usize, name: &str| {
            entry_kind(&lines, line1, name, "method", "typescript", "cats.ts")
        };
        assert_eq!(of(4, "findAll"), Some(EntryKind::Route));
        assert_eq!(of(5, "create"), Some(EntryKind::Route));
        assert_eq!(of(6, "tick"), Some(EntryKind::Handler));
        assert_eq!(of(7, "helper"), None);
        // JavaScript's method starts at its first decorator (they are inside
        // the definition there), so the ones below it are read too.
        let src = "class C {\n  @UseGuards(A)\n  @Get('/x')\n  find() {}\n}\n";
        let lines: Vec<&str> = src.lines().collect();
        let symbols = extract(src, "javascript");
        let find = symbols.iter().find(|s| s.name == "find").unwrap();
        assert_eq!(find.line, 2, "the definition starts at its first decorator");
        assert_eq!(
            entry_kind(&lines, find.line, "find", "method", "javascript", "c.js"),
            Some(EntryKind::Route)
        );
        let lines = ["export default function handler(req, res) {}"];
        assert_eq!(
            entry_kind(
                &lines,
                1,
                "handler",
                "function",
                "javascript",
                "pages/api/hello.js"
            ),
            Some(EntryKind::Route)
        );
        assert_eq!(
            entry_kind(
                &lines,
                1,
                "handler",
                "function",
                "javascript",
                "src/lambda.js"
            ),
            Some(EntryKind::Handler)
        );
        let lines = ["export async function GET(req) {}", "function helper() {}"];
        assert_eq!(
            entry_kind(
                &lines,
                1,
                "GET",
                "function",
                "typescript",
                "app/api/users/route.ts"
            ),
            Some(EntryKind::Route)
        );
        assert_eq!(
            entry_kind(
                &lines,
                2,
                "helper",
                "function",
                "typescript",
                "app/api/users/route.ts"
            ),
            None
        );
        assert_eq!(
            entry_kind(&lines, 1, "GET", "function", "typescript", "lib/route.ts"),
            None
        );
    }

    /// A `)` the decorator scan misreads (one in a comment) keeps it going
    /// through code — no further than a decorator could reach, not to the top
    /// of the file for every function.
    #[test]
    fn the_decorator_scan_is_bounded() {
        let src: String = (0..20_000)
            .map(|i| format!("x = 1  # )\ndef f{i}(): pass\n"))
            .collect();
        let lines: Vec<&str> = src.lines().collect();
        let entries = EntryPoints::new(&lines, "python", "a.py");
        let started = std::time::Instant::now();
        for i in 0..20_000 {
            let _ = entries.kind_of(2 * i + 2, &format!("f{i}"), "function");
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
    }

    /// A decorator's argument list may run over hundreds of lines (FastAPI's
    /// `responses={…}`): it is read whole.
    #[test]
    fn a_long_decorator_argument_list_is_read() {
        let src = format!(
            "@router.get(\n    \"/x\",\n    responses={{\n{}    }},\n)\ndef x(): pass\n",
            "        1: {\"description\": \"one\"},\n".repeat(500)
        );
        let lines: Vec<&str> = src.lines().collect();
        assert_eq!(
            entry_kind(&lines, lines.len(), "x", "function", "python", "a.py"),
            Some(EntryKind::Route)
        );
    }

    /// What is the file's is read once for all its symbols, and a scan above
    /// a symbol goes no further than an attribute run could: neither a long
    /// header over many methods nor many symbols under a long run of blank
    /// lines costs their product.
    #[test]
    fn a_files_symbols_are_classified_in_linear_time() {
        const N: usize = 20_000;
        let blank = "\n".repeat(100_000);
        let java = format!(
            "{blank}import io.micronaut.http.annotation.*;\nclass C {{\n{}}}\n",
            (0..N)
                .map(|i| format!("  @Get(\"/{i}\")\n  User m{i}() {{}}\n"))
                .collect::<String>()
        );
        let lines: Vec<&str> = java.lines().collect();
        let entries = EntryPoints::new(&lines, "java", "C.java");
        let first = 100_000 + 3;
        let started = std::time::Instant::now();
        for i in 0..N {
            let kind = entries.kind_of(first + 2 * i, &format!("m{i}"), "method");
            assert_eq!(kind, Some(EntryKind::Route));
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(20));

        let rust = format!(
            "{blank}{}\n",
            (0..N)
                .map(|i| format!("fn f{i}() {{}} "))
                .collect::<String>()
        );
        let lines: Vec<&str> = rust.lines().collect();
        let entries = EntryPoints::new(&lines, "rust", "a.rs");
        let started = std::time::Instant::now();
        for i in 0..N {
            let _ = entries.kind_of(100_001, &format!("f{i}"), "function");
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(20));

        // One line of tens of thousands of functions of one name, a comment
        // of unclosed brackets before them: the line is read once for all.
        let junk = "\"a[ x) ".repeat(570);
        for (tail, n) in [("func a(){};", 47_000), ("func a(x int, ", 40_000)] {
            let go = format!("/*{junk}*/ {}\n", tail.repeat(n));
            let lines: Vec<&str> = go.lines().collect();
            let entries = EntryPoints::new(&lines, "go", "a.go");
            let started = std::time::Instant::now();
            for _ in 0..n {
                let _ = entries.kind_of(1, "a", "function");
            }
            assert!(
                started.elapsed() < std::time::Duration::from_secs(20),
                "{tail}: {:?}",
                started.elapsed()
            );
        }

        // A whole file on one line (minified, generated): each symbol on it
        // does not read the line again.
        for (lang, src) in [
            (
                "java",
                format!(
                    "class C {{ {}}}",
                    (0..N)
                        .map(|i| format!("@Get void m{i}() {{}} "))
                        .collect::<String>()
                ),
            ),
            (
                "go",
                (0..N)
                    .map(|i| format!("func m{i}() {{}}; "))
                    .collect::<String>(),
            ),
        ] {
            let lines: Vec<&str> = src.lines().collect();
            let entries = EntryPoints::new(&lines, lang, "a");
            let started = std::time::Instant::now();
            for i in 0..N {
                let name = format!("m{i}");
                let _ = entries.is_test(1, &name);
                let _ = entries.kind_of(1, &name, "method");
            }
            assert!(
                started.elapsed() < std::time::Duration::from_secs(20),
                "{lang}"
            );
        }
    }

    /// A file of attribute or annotation lines that each hold hundreds of
    /// definitions: what a definition's scan up through them finds is read
    /// once for the file, not once per definition — each read the lines
    /// above it again, tens of seconds for one file — and a scan down for
    /// the line naming a method reads a bounded part of the lines below.
    #[test]
    fn a_file_of_attribute_lines_is_classified_in_linear_time() {
        // Lines just under what is read of one, to the index's file cap.
        let file = |item: fn(usize) -> String| {
            let (mut src, mut symbols) = (String::new(), Vec::new());
            for line1 in 1.. {
                let mut line = String::new();
                while line.len() + 32 < MAX_READ_LINE {
                    let n = symbols.len();
                    line += &item(n);
                    symbols.push((line1, format!("m{n}")));
                }
                src += &line;
                src.push('\n');
                if src.len() > 512 * 1024 {
                    return (src, symbols);
                }
            }
            unreachable!()
        };
        type Item = fn(usize) -> String;
        let items: [(&str, Item); 6] = [
            ("java", |n| format!("@A void m{n}() {{}} ")),
            // The line naming a method is never found.
            ("java", |n| format!("@A void m{n} () {{}} ")),
            ("rust", |n| format!("#[a] fn m{n}() {{}} ")),
            ("typescript", |n| format!("@Get() m{n}() {{}} ")),
            ("javascript", |n| format!("@Get() m{n} () {{}} ")),
            // Functions without a body: each reads its own part of the line.
            ("go", |n| format!("func m{n}(w http.ResponseWriter); ")),
        ];
        for (lang, item) in items {
            let (src, symbols) = file(item);
            let lines: Vec<&str> = src.lines().collect();
            let entries = EntryPoints::new(&lines, lang, "a");
            let started = std::time::Instant::now();
            for (line1, name) in &symbols {
                let _ = entries.is_test(*line1, name);
                let _ = entries.kind_of(*line1, name, "method");
            }
            assert!(
                started.elapsed() < std::time::Duration::from_secs(20),
                "{lang}: {} symbols took {:?}",
                symbols.len(),
                started.elapsed()
            );
        }
    }

    /// An attribute or annotation on the line of its item is that item's: a
    /// one-line test is a test, and the function under it is not. And a
    /// line longer than the scans read is read as far as they read it: the
    /// attribute, annotation or decorator it starts with still counts.
    #[test]
    fn a_one_line_definitions_marks_are_its_own() {
        let long = "x".repeat(2 * MAX_READ_LINE);
        let rust = format!(
            "#[test] fn one() {{}}\nfn helper() {{}}\n\
             #[no_mangle] pub extern \"C\" fn exported() {{}}\n\
             #[rstest]\n#[case(\"{long}\")]\nfn cases(s: &str) {{}}\n"
        );
        let lines: Vec<&str> = rust.lines().collect();
        let entries = EntryPoints::new(&lines, "rust", "a.rs");
        assert!(entries.is_test(1, "one"));
        assert!(!entries.is_test(2, "helper"));
        assert_eq!(
            entries.kind_of(3, "exported", "function"),
            Some(EntryKind::Handler)
        );
        assert!(entries.is_test(6, "cases"));
        let java = format!(
            "class C {{\n  @Test void a() {{}}\n  void b() {{}}\n\
             @Test void t() {{ assertEquals(X, f(\"{long}\")); }}\n\
             @Override public String toString() {{ return \"\"; }}\n  void c() {{}}\n}}\n"
        );
        let lines: Vec<&str> = java.lines().collect();
        let entries = EntryPoints::new(&lines, "java", "C.java");
        assert!(entries.is_test(2, "a"));
        assert!(!entries.is_test(3, "b"));
        assert!(entries.is_test(4, "t"));
        assert!(!entries.is_test(6, "c"));
        let ts = format!("class C {{\n  @Get(\"{long}\")\n  find() {{}}\n}}\n");
        let lines: Vec<&str> = ts.lines().collect();
        assert_eq!(
            entry_kind(&lines, 3, "find", "method", "typescript", "c.ts"),
            Some(EntryKind::Route)
        );
        // The one-off check reads the same.
        let lines: Vec<&str> = rust.lines().collect();
        assert!(is_test_fn(&lines, 1, "one", "rust"));
        assert!(!is_test_fn(&lines, 2, "helper", "rust"));
    }

    /// Several definitions on one line: the attributes, annotations or
    /// decorators it starts with — and those of the lines above — are the
    /// first one's, and the ones just before a name are that name's.
    #[test]
    fn several_definitions_on_one_line_each_have_their_own_marks() {
        let rust = "#[test] fn a() {} fn b() {}\n\
                    #[cfg(test)] mod t { fn helper() {} }\n\
                    #[test]\nfn c() {} fn d() {}\n\
                    #[test]\npub(crate) async unsafe fn e() {}\n\
                    #[test]\nconst fn f() {}\n\
                    #[test]\nimpl X { fn g() {} }\n\
                    #[no_mangle] pub extern \"C\" fn h() {} fn i() {}\n\
                    #[test] extern \"C\" { fn j(); }\n\
                    #[test]\nfn r#k() {}\n";
        let lines: Vec<&str> = rust.lines().collect();
        let entries = EntryPoints::new(&lines, "rust", "a.rs");
        assert!(entries.is_test(1, "a"));
        assert!(!entries.is_test(1, "b"));
        assert!(
            !entries.is_test(2, "helper"),
            "the module's, not its function's"
        );
        assert!(entries.is_test(4, "c"));
        assert!(!entries.is_test(4, "d"));
        assert!(entries.is_test(6, "e"));
        assert!(entries.is_test(8, "f"));
        assert!(!entries.is_test(10, "g"), "the impl's");
        assert_eq!(
            entries.kind_of(11, "h", "function"),
            Some(EntryKind::Handler)
        );
        assert_eq!(entries.kind_of(11, "i", "function"), None);
        assert!(!entries.is_test(12, "j"), "the block's");
        // A raw name is its symbol's with its `r#`.
        assert!(entries.is_test(14, "r#k"));
        assert!(entries.is_test(14, "k"));

        let java = "class C {\n  @Test void a() {} void b() {}\n\
                    @Test\n  void c() {} void d() {}\n\
                    void e() {} @Test void f() {}\n\
                    @GetMapping(\"/x(\") @Deprecated X g() { return h(); } void i() {}\n\
                    @Test(timeout = t()) void j() {}\n}\n";
        let lines: Vec<&str> = java.lines().collect();
        let entries = EntryPoints::new(&lines, "java", "C.java");
        assert!(entries.is_test(2, "a"));
        assert!(!entries.is_test(2, "b"));
        assert!(entries.is_test(3, "c"));
        assert!(!entries.is_test(4, "d"));
        assert!(!entries.is_test(5, "e"));
        assert!(entries.is_test(5, "f"));
        assert_eq!(entries.kind_of(6, "g", "method"), Some(EntryKind::Route));
        assert_eq!(entries.kind_of(6, "i", "method"), None);
        assert!(
            entries.is_test(7, "j"),
            "an annotation's arguments are no member"
        );

        let ts = "class C {\n  @Get() find() {} plain() {}\n\
                  @Get()\n  one() {} two() {}\n\
                  open() {} @Post() save() {}\n\
                  @Get() #own() {}\n}\n";
        let lines: Vec<&str> = ts.lines().collect();
        for lang in ["typescript", "javascript"] {
            let of = |line1, name| entry_kind(&lines, line1, name, "method", lang, "c.ts");
            assert_eq!(of(2, "find"), Some(EntryKind::Route), "{lang}");
            assert_eq!(of(2, "plain"), None, "{lang}");
            assert_eq!(of(3, "one"), Some(EntryKind::Route), "{lang}");
            assert_eq!(of(4, "two"), None, "{lang}");
            assert_eq!(of(5, "open"), None, "{lang}");
            assert_eq!(of(5, "save"), Some(EntryKind::Route), "{lang}");
            assert_eq!(of(6, "#own"), Some(EntryKind::Route), "{lang}");
        }

        let go = "func add(a, b int) int { return a + b }; \
                  func h(w http.ResponseWriter, r *http.Request) {}\n\
                  func a() { h(nil, nil) }; func b(c *gin.Context) {}\n\
                  func (s *S) ServeHTTP(w http.ResponseWriter, r *http.Request) {}; func (s *S) x() {}\n\
                  func g[T any] (c *gin.Context) {}\n";
        assert_eq!(kind_of(go, 1, "add", "go"), None);
        assert_eq!(kind_of(go, 1, "h", "go"), Some(EntryKind::Route));
        assert_eq!(kind_of(go, 2, "a", "go"), None);
        assert_eq!(kind_of(go, 2, "b", "go"), Some(EntryKind::Route));
        let lines: Vec<&str> = go.lines().collect();
        let method = |name| entry_kind(&lines, 3, name, "method", "go", "s.go");
        assert_eq!(method("ServeHTTP"), Some(EntryKind::Route));
        assert_eq!(method("x"), None);
        assert_eq!(kind_of(go, 4, "g", "go"), Some(EntryKind::Route));
        // A parameter list over several lines, a `{` in it.
        let go = "func h(w http.ResponseWriter,\n\tr *http.Request, opts map[string]interface{}) {\n}\n\
                  func j(w http.ResponseWriter,\n\tr *http.Request) { x := func(){} }\n";
        assert_eq!(kind_of(go, 1, "h", "go"), Some(EntryKind::Route));
        assert_eq!(kind_of(go, 4, "j", "go"), Some(EntryKind::Route));
        // Past what is read of a line, a function is not told.
        let long = format!(
            "{}func h(w http.ResponseWriter, r *http.Request) {{}}\n",
            "func f() {}; ".repeat(MAX_READ_LINE / 10)
        );
        assert_eq!(kind_of(&long, 1, "h", "go"), None);
    }

    /// A file whose every line is decorators only — an argument list left
    /// open keeps each one going — and a method: each line is read once for
    /// the file, not once for every method under it (twenty seconds for one
    /// file).
    #[test]
    fn a_file_of_decorator_lines_is_classified_in_linear_time() {
        let mut src = String::new();
        let mut n = 0;
        while src.len() < 512 * 1024 {
            src += &format!("@a @b @c @d(class {{ m{n}() {{}} }}\n");
            n += 1;
        }
        let lines: Vec<&str> = src.lines().collect();
        for lang in ["javascript", "typescript", "python"] {
            let entries = EntryPoints::new(&lines, lang, "a");
            let started = std::time::Instant::now();
            for i in 0..n {
                let _ = entries.kind_of(i + 1, &format!("m{i}"), "method");
            }
            assert!(
                started.elapsed() < std::time::Duration::from_secs(20),
                "{lang}: {n} methods took {:?}",
                started.elapsed()
            );
        }
    }

    /// What can follow an attribute or decorator without ending the run: a
    /// comment, and a `]` or `[` in a char literal (a lexer's test cases).
    /// And a line longer than is read holds attributes only if it ends as
    /// one does: its marks are not passed on to the next item.
    #[test]
    fn comments_and_char_literals_keep_a_run_and_a_cut_item_line_ends_it() {
        let long = "x".repeat(2 * MAX_READ_LINE);
        let rust = format!(
            "#[test_case('[' ; \"open\")]\n#[test_case(']' ; \"close\")]\nfn brackets(c: char) {{}}\n\
             #[test] /* flaky */\nfn flaky() {{}}\n\
             #[test_case(\"{long}\")] fn long_case() {{}}\nfn helper() {{}}\n\
             #[test_case(b']', '\\'', 'a')]\nfn bytes() {{}}\n"
        );
        let lines: Vec<&str> = rust.lines().collect();
        let entries = EntryPoints::new(&lines, "rust", "a.rs");
        assert!(entries.is_test(3, "brackets"));
        assert!(entries.is_test(5, "flaky"));
        assert!(entries.is_test(6, "long_case"));
        assert!(!entries.is_test(7, "helper"));
        assert!(entries.is_test(9, "bytes"));

        let ts = format!(
            "class C {{\n  @Get(':id') // one\n  findOne() {{}}\n\
             @Get(\"{long}\") find() {{}}\n  plain() {{}}\n}}\n"
        );
        let lines: Vec<&str> = ts.lines().collect();
        let of = |line1, name| entry_kind(&lines, line1, name, "method", "typescript", "c.ts");
        assert_eq!(of(3, "findOne"), Some(EntryKind::Route));
        assert_eq!(of(5, "plain"), None);
        let py = "@app.route(\"/\")  # noqa\ndef index(): pass\n";
        let lines: Vec<&str> = py.lines().collect();
        assert_eq!(
            entry_kind(&lines, 2, "index", "function", "python", "a.py"),
            Some(EntryKind::Route)
        );

        let java = format!(
            "class C {{\n  @Operation(summary = \"{long}\") public void get() {{}}\n\
             @Test void t() {{}}\n  @Test // flaky\n  void u() {{}}\n}}\n"
        );
        let lines: Vec<&str> = java.lines().collect();
        let entries = EntryPoints::new(&lines, "java", "C.java");
        assert!(!entries.is_test(2, "get"), "the next member's @Test");
        assert!(entries.is_test(3, "t"));
        assert!(entries.is_test(5, "u"));
    }

    /// A line longer than a scan for one symbol reads is told whole, once
    /// for the file: one that holds attributes or decorators only — a
    /// comment after them, an argument list wrapped onto the next line —
    /// passes their marks on; and a `#` member of a JavaScript class is
    /// code, not a comment.
    #[test]
    fn a_long_attribute_line_is_read_whole() {
        let long = "x".repeat(MAX_READ_LINE + 200);
        let rust = format!(
            "#[test]\n#[case(\"{long}\",\n \"b\")]\nfn t() {{}}\n\
             #[test]\n#[doc = \"{long}\"] // x\nfn u() {{}}\n"
        );
        let lines: Vec<&str> = rust.lines().collect();
        let entries = EntryPoints::new(&lines, "rust", "a.rs");
        assert!(entries.is_test(4, "t"));
        assert!(entries.is_test(7, "u"));

        let java = format!(
            "class C {{\n  @DisplayName(\"{long}\")\n  @Test\n  void t() {{}}\n\
             @Operation(summary = \"{long}\")\n  @GetMapping(\"/x\")\n  public X get() {{}}\n}}\n"
        );
        let lines: Vec<&str> = java.lines().collect();
        let entries = EntryPoints::new(&lines, "java", "C.java");
        assert!(entries.is_test(2, "t"));
        assert_eq!(entries.kind_of(5, "get", "method"), Some(EntryKind::Route));

        let js = format!(
            "class C {{\n  @Doc(\"{long}\")\n  @Get()\n  find() {{}}\n\
             @Get() // x\n  #find() {{}}\n  plain() {{}}\n}}\n"
        );
        let lines: Vec<&str> = js.lines().collect();
        let of = |line1, name| entry_kind(&lines, line1, name, "method", "javascript", "c.js");
        assert_eq!(of(2, "find"), Some(EntryKind::Route));
        assert_eq!(of(7, "plain"), None, "a private member is code");
        let js = "class C {\n  @Doc()\n  /* see docs */\n  @Get('/x')\n  find() {}\n}\n";
        let lines: Vec<&str> = js.lines().collect();
        assert_eq!(
            entry_kind(&lines, 2, "find", "method", "javascript", "c.js"),
            Some(EntryKind::Route),
            "read on past a comment"
        );

        let py = format!("@app.route(\"/\")\n@doc(\"{long}\")  # noqa\ndef view(): pass\n");
        let lines: Vec<&str> = py.lines().collect();
        assert_eq!(
            entry_kind(&lines, 3, "view", "function", "python", "a.py"),
            Some(EntryKind::Route)
        );
    }

    #[test]
    fn java_annotations_on_the_modifier_lines_and_go_handler_signatures() {
        let src = "@RestController\npublic class C {\n  @GetMapping(\"/x\")\n  public List<X> all() {}\n\
                   @Scheduled(fixedRate = 5) public void tick() {}\n\
                   @Override\n  public String toString() {}\n\
                   @ShellMethod(\"do\")\n  public void run() {}\n\
                   public static void main(String[] a) {}\n}\n";
        let lines: Vec<&str> = src.lines().collect();
        let of =
            |line1: usize, name: &str| entry_kind(&lines, line1, name, "method", "java", "C.java");
        assert_eq!(of(3, "all"), Some(EntryKind::Route));
        assert_eq!(of(5, "tick"), Some(EntryKind::Handler));
        assert_eq!(of(6, "toString"), None);
        assert_eq!(of(8, "run"), Some(EntryKind::Command));
        assert_eq!(of(10, "main"), Some(EntryKind::Main));
        let src = "func hello(w http.ResponseWriter,\n\tr *http.Request) {}\n\
                   func ping(c *gin.Context) {}\nfunc add(a, b int) int {}\nfunc Handler() {}\n";
        assert_eq!(kind_of(src, 1, "hello", "go"), Some(EntryKind::Route));
        assert_eq!(kind_of(src, 3, "ping", "go"), Some(EntryKind::Route));
        assert_eq!(kind_of(src, 4, "add", "go"), None);
        assert_eq!(kind_of(src, 5, "Handler", "go"), Some(EntryKind::Handler));
    }

    #[test]
    fn a_helper_taking_a_request_is_no_handler() {
        let src = "func clientIP(r *http.Request) string {\n\treturn \"\"\n}\n\
                   func writeJSON(w http.ResponseWriter, v any) {}\n\
                   func add(a, b int) int { return a + b }\n\
                   func h(w http.ResponseWriter, r *http.Request) {}\n\
                   func (s *Server) ServeHTTP(w http.ResponseWriter, r *http.Request) {}\n\
                   func bind(c *gin.Context, v any) error { return nil }\n\
                   func user(c *gin.Context) *User { return nil }\n\
                   func list(c echo.Context) error { return nil }\n";
        assert_eq!(kind_of(src, 1, "clientIP", "go"), None);
        assert_eq!(kind_of(src, 4, "writeJSON", "go"), None);
        assert_eq!(
            kind_of(src, 5, "add", "go"),
            None,
            "the next line is another function"
        );
        assert_eq!(kind_of(src, 6, "h", "go"), Some(EntryKind::Route));
        let lines: Vec<&str> = src.lines().collect();
        assert_eq!(
            entry_kind(&lines, 7, "ServeHTTP", "method", "go", "s.go"),
            Some(EntryKind::Route)
        );
        assert_eq!(kind_of(src, 8, "bind", "go"), None);
        assert_eq!(kind_of(src, 9, "user", "go"), None);
        assert_eq!(kind_of(src, 10, "list", "go"), Some(EntryKind::Route));
    }

    #[test]
    fn database_annotations_are_no_routes() {
        let dao = "@Dao\npublic interface UserDao {\n  @Query(\"SELECT * FROM user\")\n  List<User> all();\n\
                   @Delete\n  void remove(User u);\n  @Update\n  void save(User u);\n}\n";
        let lines: Vec<&str> = dao.lines().collect();
        let of =
            |line1: usize, name: &str| entry_kind(&lines, line1, name, "method", "java", "D.java");
        assert_eq!(of(4, "all"), None);
        assert_eq!(of(6, "remove"), None);
        assert_eq!(of(8, "save"), None);
        let jaxrs = "@Path(\"/u\")\npublic class R {\n  @GET\n  public User one() {}\n  @DELETE\n  public void drop() {}\n}\n";
        let lines: Vec<&str> = jaxrs.lines().collect();
        let of =
            |line1: usize, name: &str| entry_kind(&lines, line1, name, "method", "java", "R.java");
        assert_eq!(of(4, "one"), Some(EntryKind::Route));
        assert_eq!(of(6, "drop"), Some(EntryKind::Route));
        let micronaut = "import io.micronaut.http.annotation.*;\n@Controller(\"/u\")\nclass C {\n  @Get(\"/{id}\")\n  User one() {}\n}\n";
        let lines: Vec<&str> = micronaut.lines().collect();
        assert_eq!(
            entry_kind(&lines, 5, "one", "method", "java", "C.java"),
            Some(EntryKind::Route)
        );
        // Its import read from the header, past a license block whose lines
        // carry no `*`.
        let licensed = format!("/*\n Copyright\n Licensed under X\n */\npackage p;\n\n{micronaut}");
        let lines: Vec<&str> = licensed.lines().collect();
        assert_eq!(
            entry_kind(&lines, 11, "one", "method", "java", "C.java"),
            Some(EntryKind::Route)
        );
        // Still a canister's query in Rust, and a resolver's in TypeScript.
        assert_eq!(
            kind_of("#[query]\nfn balance() {}\n", 2, "balance", "rust"),
            Some(EntryKind::Route)
        );
        assert_eq!(
            kind_of(
                "@Query(() => [User])\nusers() {}\n",
                2,
                "users",
                "typescript"
            ),
            Some(EntryKind::Route)
        );
    }

    #[test]
    fn a_wrapped_route_attribute_is_read() {
        let src = "#[get(\n    \"/users/<id>\",\n    format = \"json\"\n)]\nfn user(id: u32) {}\n\
                   let xs = [\n    1,\n];\nfn plain() {}\n";
        assert_eq!(kind_of(src, 5, "user", "rust"), Some(EntryKind::Route));
        assert_eq!(
            kind_of(src, 9, "plain", "rust"),
            None,
            "an array is no attribute"
        );
    }

    #[test]
    fn keys_round_trip_and_unknown_keys_read_as_no_entry() {
        for k in EntryKind::ALL {
            assert_eq!(EntryKind::from_key(k.key()), Some(*k));
            assert_eq!(k.label(), k.key());
        }
        assert_eq!(EntryKind::from_key("teleport"), None);
        assert!(EntryKind::Main < EntryKind::Route && EntryKind::Route < EntryKind::Handler);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "a look at what the outline makes of a file (OUTLINE_LANG, OUTLINE_FILE)"]
    fn probe_the_outline_of_a_file() {
        let (Ok(lang), Ok(file)) = (std::env::var("OUTLINE_LANG"), std::env::var("OUTLINE_FILE"))
        else {
            return;
        };
        let source = std::fs::read_to_string(file).unwrap();
        for l in extract_located(&source, &lang) {
            let s = &l.symbol;
            println!(
                "{} {} [{}] lines {}-{} decl {}",
                s.line, s.name, s.kind, s.line, s.end_line, l.decl_line
            );
        }
        if lang == "rust" {
            for b in rust_impl_blocks(&source) {
                println!("impl {} lines {}-{}", b.label, b.line, b.end_line);
            }
        }
    }

    #[test]
    fn extracts_rust_symbols() {
        let src =
            "pub struct Point { x: f64 }\n\npub fn origin() -> Point {\n    Point { x: 0.0 }\n}\n";
        let symbols = extract(src, "rust");
        let names: Vec<&str> = symbols.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"Point"), "symbols: {symbols:?}");
        assert!(names.contains(&"origin"), "symbols: {symbols:?}");
        let origin = symbols.iter().find(|s| s.name == "origin").unwrap();
        assert_eq!(origin.line, 3);
    }

    /// A function is a method in an `impl` or a trait, and nowhere else:
    /// the functions of an inline module were listed as methods.
    #[test]
    fn a_modules_functions_are_functions() {
        let src = "mod inner {\n    pub fn helper() {}\n    pub struct S;\n    impl S {\n        pub fn m(&self) {}\n    }\n}\n\
                   pub trait T {\n    fn provided(&self) {}\n}\n";
        let kinds: Vec<(String, String)> = extract(src, "rust")
            .into_iter()
            .map(|s| (s.name, s.kind))
            .collect();
        let kind = |name: &str| {
            kinds
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, k)| k.as_str())
                .unwrap_or_else(|| panic!("no {name} in {kinds:?}"))
        };
        assert_eq!(kind("helper"), "function");
        assert_eq!(kind("m"), "method");
        assert_eq!(kind("provided"), "method");
        assert_eq!(kind("inner"), "module");
    }

    #[test]
    fn extracts_dart_symbols() {
        let src = "class Point {\n  final double x;\n  Point(this.x);\n  double get magnitude => x;\n}\n\nPoint origin() => Point(0.0);\n";
        let symbols = extract(src, "dart");
        let names: Vec<&str> = symbols.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"Point"), "symbols: {symbols:?}");
        assert!(names.contains(&"origin"), "symbols: {symbols:?}");
    }

    #[test]
    fn extracts_typescript_source_symbols() {
        let src = "export type Kind = \"a\" | \"b\";\n\
                   export interface Token { kind: Kind }\n\
                   export function tokenize(s: string): Token[] { return []; }\n\
                   const isDigit = (c: string): boolean => c >= \"0\";\n\
                   export class Parser {\n  parse(): number { return 0; }\n}\n";
        let symbols = extract(src, "typescript");
        let names: Vec<&str> = symbols.iter().map(|s| s.name.as_str()).collect();
        // The bundled query only found `Token`; the source-oriented one gets all.
        for want in ["Kind", "Token", "tokenize", "isDigit", "Parser", "parse"] {
            assert!(names.contains(&want), "missing {want} in {names:?}");
        }
    }

    #[test]
    fn extracts_typescript_interface_members_and_class_fields() {
        // Interface members (incl. function-typed properties, where libraries put
        // JSDoc) and class fields are surfaced — but an inline object-type
        // property in a parameter annotation is NOT swept in.
        let src = "export interface Chalk {\n\
                   \x20 rgb: (r: number, g: number, b: number) => Chalk;\n\
                   \x20 level: number;\n\
                   \x20 apply(opts: { inline: boolean }): void;\n\
                   }\n\
                   export class Styler {\n  cache = new Map();\n  build() {}\n}\n";
        let symbols = extract(src, "typescript");
        let names: Vec<&str> = symbols.iter().map(|s| s.name.as_str()).collect();
        // Interface property members and the class field are present.
        for want in ["rgb", "level", "apply", "cache", "build"] {
            assert!(names.contains(&want), "missing {want} in {names:?}");
        }
        // The inline object-type property `inline` must NOT be captured.
        assert!(
            !names.contains(&"inline"),
            "over-captured inline type prop: {names:?}"
        );
        // Kinds are tagged correctly.
        let kind = |n: &str| {
            symbols
                .iter()
                .find(|s| s.name == n)
                .map(|s| s.kind.as_str())
        };
        assert_eq!(kind("rgb"), Some("property"));
        assert_eq!(kind("level"), Some("property"));
        assert_eq!(kind("cache"), Some("field"));
    }

    #[test]
    fn language_without_tags_query_yields_empty() {
        assert!(extract("a = 1\n", "klingon").is_empty());
    }
}

#[cfg(test)]
mod ordinal_tests {
    use super::*;

    fn sym(name: &str, kind: &str, line: usize) -> Symbol {
        Symbol {
            name: name.to_string(),
            kind: kind.to_string(),
            line,
            end_line: line,
        }
    }

    /// A list exercising every case the two definitions could disagree on:
    /// same-name callables of both kinds, a same-name NON-callable before and
    /// after them, two same-name callables on one line, and a name that only
    /// ever appears as a type.
    fn representative() -> Vec<Symbol> {
        vec![
            sym("helper", "function", 1),
            sym("new", "struct", 5),
            sym("new", "method", 10),
            sym("new", "function", 20),
            sym("new", "struct", 25),
            sym("new", "method", 30),
            sym("default", "method", 40),
            sym("dup", "method", 50),
            sym("dup", "function", 50),
            sym("dup", "method", 60),
            sym("Point", "struct", 70),
        ]
    }

    /// The ordinal is a cache identity, so `fn_ordinals` must reproduce the
    /// exact numbers the one-at-a-time scan produced, not merely agree with
    /// itself. These literals were captured by running the pre-existing
    /// `fn_ordinal` over `representative()` before `fn_ordinals` existed.
    #[test]
    fn batch_ordinals_match_the_captured_pre_change_output() {
        let syms = representative();
        assert_eq!(fn_ordinals(&syms), vec![0, 0, 0, 1, 2, 2, 0, 0, 0, 2, 0]);

        // Same multiset in the opposite order: `fn_ordinals` groups and sorts
        // rather than trusting `extract`'s line ordering, so a differently
        // ordered list must still reproduce the per-symbol scan.
        let mut rev = representative();
        rev.reverse();
        assert_eq!(fn_ordinals(&rev), vec![0, 2, 0, 0, 0, 2, 2, 1, 0, 0, 0]);
    }

    /// The invariant that keeps the two from drifting: equality at EVERY index,
    /// including the non-callables.
    #[test]
    fn batch_ordinals_equal_the_per_symbol_scan_at_every_index() {
        for syms in [
            representative(),
            extract(
                "impl A { fn new() {} fn go(&self) {} }\nimpl B { fn new() {} }\nfn new() {}\n",
                "rust",
            ),
        ] {
            let batch = fn_ordinals(&syms);
            let one_by_one: Vec<u32> = syms.iter().map(|s| fn_ordinal(&syms, s)).collect();
            assert_eq!(batch, one_by_one, "symbols: {syms:?}");
        }
    }

    /// The worst case for a per-symbol rescan — every symbol the same name —
    /// counted rather than timed: one binary search per symbol is
    /// N·(log₂N + 1) comparisons, where the quadratic form this replaced does
    /// N²/2 (1.8·10⁹ here). A count cannot flake on a loaded CI box, and it
    /// fails for the real reason.
    #[test]
    fn all_same_name_callables_stay_subquadratic() {
        const N: usize = 60_000;
        let syms: Vec<Symbol> = (1..=N).map(|i| sym("same", "method", i)).collect();
        let (ordinals, work) = work::measure(|| fn_ordinals(&syms));
        // Every entry is preceded by exactly the ones on lower lines.
        assert!(
            ordinals.iter().enumerate().all(|(i, o)| *o == i as u32),
            "ordinals diverged at large N"
        );
        // ⌈log₂N⌉ + 2 per symbol: a binary search's worst case plus slack.
        let log2 = (usize::BITS - N.leading_zeros()) as usize;
        let bound = N * (log2 + 2);
        assert!(
            work <= bound,
            "fn_ordinals did {work} comparisons for {N} symbols (bound {bound}) — the per-symbol rescan is back"
        );
    }
}

#[cfg(test)]
mod test_attr_tests {
    use super::*;

    /// A `test` substring in an attribute's ARGUMENTS is not a test marker.
    /// Matching it filed ordinary functions under Tests and excluded them
    /// from the uncalled-function analysis.
    #[test]
    fn arguments_containing_test_do_not_mark_a_test() {
        let src = "\
#[cfg(feature = \"contest\")]
fn helper() {}

#[serde(rename = \"latest\")]
fn renamed() {}
";
        let lines: Vec<&str> = src.lines().collect();
        assert!(!is_test_fn(&lines, 2, "helper", "rust"));
        assert!(!is_test_fn(&lines, 5, "renamed", "rust"));
    }

    /// The shapes that must keep matching.
    #[test]
    fn test_attribute_paths_still_match() {
        for attr in [
            "#[test]",
            "#[tokio::test]",
            "#[test_log::test]",
            "#[rstest]",
            "#[test_case(1, 2)]",
            "#[wasm_bindgen_test]",
            "#[cfg(test)]",
            "#[cfg(any(test, feature = \"x\"))]",
            "#[cfg(all(test, unix))]",
            // Double negation is still a test build.
            "#[cfg(not(not(test)))]",
            // `cfg_attr` applies the attribute, so the attribute decides.
            "#[cfg_attr(feature = \"e2e\", test)]",
            "#[cfg_attr(not(target_arch = \"wasm32\"), tokio::test)]",
        ] {
            let src = format!("{attr}\nfn f() {{}}\n");
            let lines: Vec<&str> = src.lines().collect();
            assert!(
                is_test_fn(&lines, 2, "f", "rust"),
                "{attr} must mark a test"
            );
        }
    }

    /// An attribute rustfmt wrapped over several lines, below the test one,
    /// does not end the run at its closing `)]`.
    #[test]
    fn a_wrapped_attribute_below_the_test_one_is_skipped_over() {
        let src = "\
#[test]
#[should_panic(
    expected = \"a message long enough for rustfmt to wrap the attribute\"
)]
fn t() {}

let x = 1;
#[inline(
    always
)]
fn not_a_test() {}
";
        let lines: Vec<&str> = src.lines().collect();
        assert!(is_test_fn(&lines, 5, "t", "rust"));
        assert!(!is_test_fn(&lines, 11, "not_a_test", "rust"));
    }

    /// A `test` the predicate NEGATES, or one that only ever appears inside a
    /// string literal, marks the opposite of a test. Both used to match: the
    /// bare-token scan split `"test-utils"` on the hyphen, and it could not
    /// see `not(…)` at all.
    #[test]
    fn negated_and_quoted_tests_do_not_mark_a_test() {
        for attr in [
            "#[cfg(not(test))]",
            "#[cfg(all(not(test), unix))]",
            "#[cfg(feature = \"test-utils\")]",
            "#[cfg(feature = \"test\")]",
            "#[cfg(feature = \"integration-test\")]",
            // The CONDITION of a cfg_attr is not what gets applied.
            "#[cfg_attr(test, derive(Debug))]",
            "#[cfg_attr(all(test, unix), ignore)]",
        ] {
            let src = format!("{attr}\nfn f() {{}}\n");
            let lines: Vec<&str> = src.lines().collect();
            assert!(
                !is_test_fn(&lines, 2, "f", "rust"),
                "{attr} must NOT mark a test"
            );
        }
    }
}

#[cfg(test)]
mod located_tests {
    use super::*;

    fn find<'a>(items: &'a [Located], name: &str) -> &'a Located {
        items
            .iter()
            .find(|l| l.symbol.name == name)
            .unwrap_or_else(|| panic!("no {name} in {items:?}"))
    }

    /// A macro written `macro_rules ! name { … }`, as code a tool printed
    /// has it, is a macro of the outline, on its own lines; a comment's
    /// words of the same shape are left alone.
    #[test]
    fn a_macro_rules_printed_with_spaces_is_a_macro() {
        let src = [
            "// macro_rules ! in_a_comment { }",
            "pub mod user {",
            "    #[macro_export]",
            "    macro_rules ! _select_user { ($ x : ident) => { $ x } ; }",
            "    pub use _select_user as select;",
            "    macro_rules! plain { () => {}; }",
            "    pub fn after() {}",
            "}",
            "",
        ]
        .join("\n");
        let items = extract_located(&src, "rust");
        let macros: Vec<(&str, usize)> = items
            .iter()
            .filter(|l| l.symbol.kind == "macro")
            .map(|l| (l.symbol.name.as_str(), l.symbol.line))
            .collect();
        assert_eq!(macros, [("_select_user", 4), ("plain", 6)]);
        assert_eq!(find(&items, "after").symbol.line, 7);
    }

    /// The tree, not brace counting, says where a function's body is — and a
    /// C prototype has none, so it can never borrow the next function's body.
    /// A GNU-style definition starts on the return-type line above its name.
    #[test]
    fn c_definitions_have_bodies_and_prototypes_do_not() {
        let src = "/** Doc. */\nstatic int\nfoo(void)\n{\n  return 1;\n}\nint bar(int);\nint *baz(void);\n";
        let items = extract_located(src, "c");
        let foo = find(&items, "foo");
        assert_eq!(foo.symbol.line, 3, "the name's line");
        assert_eq!(foo.decl_line, 2, "the declaration starts at `static int`");
        assert_eq!(foo.body, Some((2, 6)));
        assert!(find(&items, "bar").is_bodyless_callable());
        assert!(
            find(&items, "baz").is_bodyless_callable(),
            "pointer declarator"
        );
    }

    /// The innermost symbol whose `[line, end_line]` holds `line1` — the
    /// lookup the explanation panel, the Ask context and the "reading
    /// context" make for the caret.
    fn at_caret(symbols: &[Symbol], line1: usize) -> Option<&str> {
        symbols
            .iter()
            .filter(|s| s.line <= line1 && line1 <= s.end_line)
            .min_by_key(|s| s.end_line - s.line)
            .map(|s| s.name.as_str())
    }

    /// `end_line` is the end of the whole definition. For C, C++ and Dart the
    /// tag is the declarator / signature, which stops before the body, so a
    /// caret inside the body used to be "in no function".
    #[test]
    fn end_line_covers_the_body_where_the_tag_does_not() {
        let c = "static int\nfoo(void)\n{\n  return 1;\n}\nint bar(int);\n";
        let symbols = extract(c, "c");
        let foo = symbols.iter().find(|s| s.name == "foo").unwrap();
        assert_eq!((foo.line, foo.end_line), (2, 5), "{symbols:?}");
        assert_eq!(at_caret(&symbols, 4), Some("foo"));
        let bar = symbols.iter().find(|s| s.name == "bar").unwrap();
        assert_eq!(bar.end_line, 6, "a prototype has no body to reach");

        let cpp =
            "class A {\n  void draw() {\n    paint();\n  }\n};\nvoid A::draw2() {\n  paint();\n}\n";
        let symbols = extract(cpp, "cpp");
        assert_eq!(at_caret(&symbols, 3), Some("draw"), "{symbols:?}");
        assert_eq!(at_caret(&symbols, 7), Some("draw2"), "{symbols:?}");

        let dart = "class A {\n  void g() {\n    f();\n  }\n}\n";
        let symbols = extract(dart, "dart");
        assert_eq!(at_caret(&symbols, 3), Some("g"), "{symbols:?}");

        // Where the tag already spans the body, nothing changes.
        let rust = "fn f() {\n    g();\n}\n";
        let f = &extract(rust, "rust")[0];
        assert_eq!((f.line, f.end_line), (1, 3));
    }

    /// A function's own calls are the calls in its body. Filtering by the
    /// caller NAME gave a file's second `new` the first one's callees too.
    #[test]
    fn calls_made_by_a_function_are_its_bodys_calls() {
        let src = "\
struct A;
struct B;
impl A {
    fn new() -> A { build_a() }
}
impl B {
    fn new() -> B {
        fn new() -> B { build_inner() }
        build_b()
    }
}
fn build_a() -> A { A }
fn build_b() -> B { B }
fn build_inner() -> B { B }
";
        let a = analyze(src, "rust").unwrap();
        let callees = |ordinal: u32| -> Vec<&str> {
            let f = a.function("new", ordinal).expect("the function exists");
            let mut v: Vec<&str> = a.calls_made_by(f).map(|c| c.callee.as_str()).collect();
            v.sort();
            v
        };
        assert_eq!(callees(0), vec!["build_a"]);
        assert_eq!(
            callees(1),
            vec!["build_b"],
            "the nested `new` keeps its own call"
        );
        assert_eq!(callees(2), vec!["build_inner"]);
        assert!(a.function("new", 3).is_none());
        assert!(a.function("A", 0).is_none(), "a type is not a function");

        // A declaration without a body makes no calls.
        let c = analyze("int f(void);\nint g(void) { return f(); }\n", "c").unwrap();
        let f = c.function("f", 0).unwrap();
        assert_eq!(c.calls_made_by(f).count(), 0);
    }

    /// A C++ member is owned by its class whether it is declared inside the
    /// class or defined outside it under a qualifier. Two classes' `draw`s
    /// are two owners; a namespace member is owned by its namespace.
    #[test]
    fn cpp_members_are_owned_by_their_class_wherever_written() {
        let src = "struct A { void draw(); };\nvoid A::draw() {}\nvoid B::draw() {}\nvoid free_fn() {}\n\
                   namespace geo {\ndouble area(double r);\n}\ndouble geo::area(double r) { return r; }\n";
        let items = extract_located(src, "cpp");
        let at = |line: usize| {
            &items
                .iter()
                .find(|l| l.symbol.line == line && is_callable(&l.symbol.kind))
                .unwrap_or_else(|| panic!("no callable on line {line}: {items:?}"))
                .owner
        };
        assert_eq!(at(1).member_of.as_deref(), Some("A"));
        assert_eq!(at(2).member_of.as_deref(), Some("A"));
        assert_eq!(at(3).member_of.as_deref(), Some("B"));
        assert_eq!(at(4).member_of, None);
        assert!(at(1).same_as(at(2)), "declared in A, defined as A::draw");
        assert!(!at(2).same_as(at(3)), "A::draw and B::draw");
        assert!(!at(3).same_as(at(4)), "a member and a free function");
        assert!(at(6).same_as(at(8)), "geo::area, declared and defined");

        // The qualifier that counts is the innermost, template arguments
        // dropped. (The bundled C++ tags query does not list these forms
        // today; the owner is read off the declarator all the same.)
        for (src, want) in [
            ("void ns::A::draw() {}\n", "A"),
            ("template <class T> void Box<T>::put(T) {}\n", "Box"),
        ] {
            let tree = crate::highlight::parse(src, Lang::Cpp).unwrap();
            let mut stack = vec![tree.root_node()];
            let mut declarator = None;
            while let Some(n) = stack.pop() {
                if n.kind() == "function_declarator" {
                    declarator = Some(n);
                    break;
                }
                let mut cursor = n.walk();
                stack.extend(n.children(&mut cursor));
            }
            let owner = owner_of(declarator.expect("a declarator"), src, Lang::Cpp);
            assert_eq!(owner.member_of.as_deref(), Some(want), "{src}");
        }

        // Elsewhere the enclosing body decides: two object literals' entries
        // are two owners, a class's methods one.
        let ts = "const a = { run: () => 1 };\nconst b = { run: () => 2 };\nclass K {\n  f(): void {}\n  g(): void {}\n}\n";
        let items = extract_located(ts, "typescript");
        let owner = |name: &str, line: usize| {
            items
                .iter()
                .find(|l| l.symbol.name == name && l.symbol.line == line)
                .map(|l| l.owner.clone())
                .unwrap_or_else(|| panic!("no {name}@{line}: {items:?}"))
        };
        assert!(!owner("run", 1).same_as(&owner("run", 2)));
        assert!(owner("f", 4).same_as(&owner("g", 5)));
    }

    /// A statement in a function body that reads like a declarator — a
    /// value built with arguments, a Qt `emit`, a local prototype — is not a
    /// function of the file; a prototype at file scope or in a class is.
    #[test]
    fn a_declarator_inside_a_function_body_is_no_function() {
        let src = "void run();\nstruct W { void tick(); };\nvoid go() {\n  std::string s(path);\n  emit finished();\n  int helper(int);\n}\n";
        let names: Vec<String> = extract_located(src, "cpp")
            .into_iter()
            .filter(|l| is_callable(&l.symbol.kind))
            .map(|l| l.symbol.name)
            .collect();
        for local in ["s", "finished", "helper"] {
            assert!(!names.contains(&local.to_string()), "{names:?}");
        }
        assert!(names.contains(&"run".to_string()), "{names:?}");
        assert!(names.contains(&"go".to_string()), "{names:?}");
        let names: Vec<String> = extract_located(src, "cpp")
            .into_iter()
            .map(|l| l.symbol.name)
            .collect();
        assert!(names.contains(&"tick".to_string()), "{names:?}");

        // A conversion operator a macro hid from the grammar names no
        // function `string_view` or `S`; the constructor beside it stays.
        let src = "template <typename Char> class basic_string_view {\n public:\n  FMT_CONSTEXPR basic_string_view(const Char* s) {}\n  FMT_CONSTEXPR operator fmt::string_view() const noexcept { return {}; }\n  template <typename S> FMT_CONSTEXPR operator S() const { return {}; }\n};\n";
        let names: Vec<String> = extract_located(src, "cpp")
            .into_iter()
            .filter(|l| is_callable(&l.symbol.kind))
            .map(|l| l.symbol.name)
            .collect();
        assert_eq!(names, ["basic_string_view"], "{names:?}");
    }

    #[test]
    fn a_cpp_template_declaration_starts_at_its_template_line() {
        let src = "template <typename T>\nT biggest(T a, T b) {\n  return a;\n}\n";
        let items = extract_located(src, "cpp");
        let f = find(&items, "biggest");
        assert_eq!(f.decl_line, 1);
        assert_eq!(f.body, Some((1, 4)));
    }

    /// Overload signatures, interface members and abstract methods declare a
    /// function without defining one.
    #[test]
    fn bodyless_declarations_across_languages() {
        let ts = "export function make<T>(x: T): T;\nexport function make(x: unknown) {\n  return x;\n}\ninterface I { run(): void; }\n";
        let items = extract_located(ts, "typescript");
        let makes: Vec<&Located> = items.iter().filter(|l| l.symbol.name == "make").collect();
        assert_eq!(makes.len(), 2, "{items:?}");
        assert_eq!(makes[0].body, None, "the overload signature");
        assert_eq!(makes[1].body, Some((2, 4)), "the implementation");
        assert!(find(&items, "run").is_bodyless_callable());

        let java = "abstract class A {\n  abstract void f();\n  void g() {\n    f();\n  }\n}\n";
        let items = extract_located(java, "java");
        assert!(find(&items, "f").is_bodyless_callable());
        assert_eq!(find(&items, "g").body, Some((3, 5)));

        let dart =
            "abstract class A {\n  void f();\n  void g() {\n    f();\n  }\n}\nvoid top() {}\n";
        let items = extract_located(dart, "dart");
        assert!(find(&items, "f").is_bodyless_callable(), "{items:?}");
        assert_eq!(find(&items, "g").body, Some((3, 5)), "{items:?}");
        assert_eq!(find(&items, "top").body, Some((7, 7)), "{items:?}");

        let go = "package p\nfunc F() {\n\tG()\n}\n";
        assert_eq!(find(&extract_located(go, "go"), "F").body, Some((2, 4)));
    }

    /// A function-valued class field is a method (TypeScript and JavaScript),
    /// and a Java constructor is an outline entry the call graph can use.
    #[test]
    fn function_valued_fields_and_constructors_are_callables() {
        let ts = "class K {\n  handler = () => { go(); };\n  count = 0;\n}\n";
        let items = extract_located(ts, "typescript");
        assert_eq!(find(&items, "handler").symbol.kind, "method");
        assert_eq!(find(&items, "count").symbol.kind, "field");

        let js = "class K {\n  handler = () => { go(); };\n}\n";
        assert_eq!(
            find(&extract_located(js, "javascript"), "handler")
                .symbol
                .kind,
            "method"
        );

        let java = "class A {\n  A() { init(); }\n  void init() {}\n}\n";
        let items = extract_located(java, "java");
        assert!(
            items
                .iter()
                .any(|l| l.symbol.name == "A" && l.symbol.kind == "method"),
            "{items:?}"
        );
    }

    /// A Python class's fields — a dataclass's, a model's, an enum's
    /// members — are its items, as a module's assignments are the module's;
    /// a function's local and a method's assignment to `self` are not.
    #[test]
    fn python_class_fields_and_module_constants_are_outlined() {
        let src = "MAX_RETRIES = 3\nlogger = make()\n\n\
                   @dataclass\nclass Point:\n    x: float\n    y: float = 0.0\n    label = 'p'\n\n    \
                   def norm(self):\n        total = self.x + self.y\n        self.cached = total\n        return total\n\n\
                   class Colour(Enum):\n    RED = 1\n    GREEN = 2\n";
        let symbols = extract(src, "python");
        let seen: Vec<(&str, &str)> = symbols
            .iter()
            .map(|s| (s.name.as_str(), s.kind.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                ("MAX_RETRIES", "constant"),
                ("logger", "variable"),
                ("Point", "class"),
                ("x", "field"),
                ("y", "field"),
                ("label", "field"),
                ("norm", "function"),
                ("Colour", "class"),
                ("RED", "field"),
                ("GREEN", "field"),
            ]
        );
    }

    /// A Python module's assignments are what they declare: a constant by
    /// its capitals, a type alias (PEP 695's `type`, generic or not, an
    /// annotated `TypeAlias`, a `NewType` or `TypeVar`) as a type, anything
    /// else a variable. A function's `@overload` signatures are one entry —
    /// its implementation's, or in a stub file its last signature's — not
    /// one per signature; a property and its setter stay two.
    #[test]
    fn python_aliases_variables_and_overloads_are_outlined_as_they_are() {
        let src = "\
from typing import overload, NewType, TypeAlias, TypeVar
import typing

TIMEOUT_S = 30
_DEFAULT_HOST = 'localhost'
app = make_app()
__all__ = ['parse']
type Vector = list[float]
type Pair[T] = tuple[T, T]
Matrix: TypeAlias = list[Vector]
UserId = NewType('UserId', int)
T = TypeVar('T')

@overload
def parse(x: int) -> int: ...
@typing.overload
def parse(x: str) -> str: ...
def parse(x):
    return x

class Reader:
    @overload
    def read(self, n: int) -> bytes: ...
    @overload
    def read(self) -> bytes: ...
    def read(self, n=-1):
        return b''

    @property
    def size(self): return 0
    @size.setter
    def size(self, v): pass

@overload
def stub_only(x: int) -> int: ...
@overload
def stub_only(x: str) -> str: ...
";
        let symbols = extract(src, "python");
        let seen: Vec<(&str, &str, usize)> = symbols
            .iter()
            .map(|s| (s.name.as_str(), s.kind.as_str(), s.line))
            .collect();
        assert_eq!(
            seen,
            [
                ("TIMEOUT_S", "constant", 4),
                ("_DEFAULT_HOST", "constant", 5),
                ("app", "variable", 6),
                ("__all__", "variable", 7),
                ("Vector", "type", 8),
                ("Pair", "type", 9),
                ("Matrix", "type", 10),
                ("UserId", "type", 11),
                ("T", "type", 12),
                ("parse", "function", 18),
                ("Reader", "class", 21),
                ("read", "function", 26),
                ("size", "function", 30),
                ("size", "function", 32),
                ("stub_only", "function", 37),
            ]
        );
    }

    #[test]
    fn rust_methods_know_their_container() {
        let src = "trait T {\n  fn provided(&self) {}\n  fn required(&self);\n}\nstruct S;\nimpl T for S {\n  fn required(&self) {}\n}\nimpl S {\n  fn inherent(&self) {}\n}\nfn free() {}\n";
        let items = extract_located(src, "rust");
        assert_eq!(find(&items, "provided").container, Some(Container::Trait));
        let required: Vec<&Located> = items
            .iter()
            .filter(|l| l.symbol.name == "required")
            .collect();
        // The trait's own `fn required(&self);` is its item too, declared
        // without a body; then the implementation's.
        assert_eq!(required.len(), 2, "{items:?}");
        assert!(required[0].is_bodyless_callable(), "{items:?}");
        assert_eq!(required[0].container, Some(Container::Trait));
        assert_eq!(required[1].container, Some(Container::TraitImpl));
        assert_eq!(find(&items, "inherent").container, Some(Container::Impl));
        assert_eq!(find(&items, "free").container, None);

        // An impl's associated type is the impl's; a module's alias is nobody's.
        let src = "struct S;\nimpl Iterator for S {\n  type Item = u8;\n  fn next(&mut self) -> Option<u8> { None }\n}\nimpl S {\n  type Own = u16;\n}\ntype Free = u32;\n";
        let items = extract_located(src, "rust");
        assert_eq!(find(&items, "Item").container, Some(Container::TraitImpl));
        assert_eq!(find(&items, "Own").container, Some(Container::Impl));
        assert_eq!(find(&items, "Free").container, None);

        // A trait's associated type is its item; an `extern` block's
        // functions are the module's, declared without a body.
        let src = "trait Shape {\n  type Unit: Copy;\n  fn area(&self) -> f64;\n}\nextern \"C\" {\n  fn abs(x: i32) -> i32;\n  static ERRNO: i32;\n}\n";
        let items = extract_located(src, "rust");
        let unit = find(&items, "Unit");
        assert_eq!(unit.symbol.kind, "type", "{items:?}");
        assert_eq!(unit.container, Some(Container::Trait));
        let abs = find(&items, "abs");
        assert_eq!(abs.symbol.kind, "function", "{items:?}");
        assert_eq!(abs.container, None);
        assert!(abs.is_bodyless_callable(), "{items:?}");
        // A `static` is a static, as rustdoc lists it — not a constant.
        assert_eq!(find(&items, "ERRNO").symbol.kind, "static");
    }

    /// One parse yields all three facts, identical to the separate extractors.
    #[test]
    fn analyze_matches_the_separate_extractors() {
        let src = "use crate::a::b;\nfn helper() {}\nfn caller() {\n    helper();\n}\n";
        let a = analyze(src, "rust").expect("rust parses");
        assert_eq!(a.lang, Lang::Rust);
        let separate = extract(src, "rust");
        assert_eq!(a.symbols.len(), separate.len());
        for (l, s) in a.symbols.iter().zip(&separate) {
            assert!(same_symbol(&l.symbol, s), "{l:?} vs {s:?}");
        }
        assert_eq!(a.imports, crate::imports::imports_of(src, "rust"));
        assert_eq!(a.calls, crate::projectcalls::calls_of(src, "rust"));
        assert!(analyze(src, "klingon").is_none());
    }

    #[test]
    fn scoped_analysis_reuses_one_parse_without_changing_raw_analysis() {
        let src =
            "pub mod a { pub struct A; use self::A; } pub mod b { pub struct B; use self::B; }";
        let start = crate::highlight::parses_on_this_thread();
        let scoped = analyze_scoped(src, "rust").unwrap();
        assert_eq!(crate::highlight::parses_on_this_thread() - start, 1);
        let raw = analyze(src, "rust").unwrap();
        assert_eq!(raw.imports, crate::imports::imports_of(src, "rust"));
        assert_eq!(
            scoped.imports,
            crate::rustscope::scope_rust_imports(src, raw.imports)
        );
        assert_eq!(
            scoped
                .imports
                .iter()
                .map(|i| i.module.as_str())
                .collect::<Vec<_>>(),
            ["self::a::A", "self::b::B"]
        );
        assert_eq!(scoped.calls, raw.calls);
        assert_eq!(scoped.symbols, raw.symbols);
        for (lang, source) in [
            (
                "python",
                "from . import views\ndef f():\n    return views.x()\n",
            ),
            (
                "typescript",
                "import { x } from './x'; export function f() { return x(); }",
            ),
        ] {
            let start = crate::highlight::parses_on_this_thread();
            let scoped = analyze_scoped(source, lang).unwrap();
            assert_eq!(crate::highlight::parses_on_this_thread() - start, 1);
            assert_eq!(scoped.imports, analyze(source, lang).unwrap().imports);
        }
    }

    #[test]
    fn a_language_without_an_outline_is_an_error_not_an_empty_file() {
        assert_eq!(
            try_extract_located("x", "klingon"),
            Err(QueryError::Unsupported)
        );
        assert_eq!(try_extract_located("", "rust"), Ok(Vec::new()));
    }

    /// A SQL file's outline: its tables (unquoted) with their columns, views,
    /// functions, triggers and types, each by the name its `CREATE` gives —
    /// never the table a trigger is `ON`, nor what a function returns.
    #[test]
    fn a_sql_outline_lists_the_objects_a_schema_creates() {
        let src = "CREATE TABLE IF NOT EXISTS \"Users\" (\n  id int PRIMARY KEY,\n  email text\n);\n\
                   CREATE VIEW active AS SELECT * FROM \"Users\";\n\
                   CREATE MATERIALIZED VIEW totals AS SELECT 1;\n\
                   CREATE FUNCTION touch() RETURNS trigger AS $$ BEGIN RETURN NEW; END $$ LANGUAGE plpgsql;\n\
                   CREATE TRIGGER touched BEFORE UPDATE ON \"Users\" FOR EACH ROW EXECUTE PROCEDURE touch();\n\
                   CREATE TYPE mood AS ENUM ('sad', 'ok');\n";
        let items = extract_located(src, "sql");
        let got: Vec<(&str, &str)> = items
            .iter()
            .map(|l| (l.symbol.name.as_str(), l.symbol.kind.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("Users", "table"),
                ("id", "field"),
                ("email", "field"),
                ("active", "view"),
                ("totals", "view"),
                ("touch", "function"),
                ("touched", "trigger"),
                ("mood", "type"),
            ],
            "{items:#?}"
        );
        let users = &items[0];
        assert_eq!((users.symbol.line, users.symbol.end_line), (1, 4));
        assert_eq!(
            &src[users.declaration.0..users.signature_end].trim_end(),
            &"CREATE TABLE IF NOT EXISTS \"Users\"",
            "a table's signature is its name, not its columns"
        );
    }

    /// A Lean outline: a dotted name read whole, the kind of a `definition`
    /// from its keyword, and the declaration starting at its attributes and
    /// modifiers (where its doc sits above).
    #[test]
    fn a_lean_outline_reads_whole_names_and_kinds_from_keywords() {
        let src = "namespace Geo\n\
                   def Point.norm (p : Nat) : Nat := p\n\
                   @[simp] theorem norm_zero : Point.norm 0 = 0 := rfl\n\
                   lemma helper : True := trivial\n\
                   private def hidden := 1\n\
                   instance instInhabited : Inhabited Nat := ⟨0⟩\n\
                   structure Point where\n  x : Nat\n  y : Nat\n\
                   class Shape (α : Type) where\n  area : α → Nat\n\
                   inductive Color where\n  | red\n  | green\n\
                   axiom choice : True\n\
                   example : 2 + 2 = 4 := by\n  decide\n\
                   instance : Inhabited Point := ⟨⟨0, 0⟩⟩\n\
                   end Geo\n";
        let items = extract_located(src, "lean");
        let got: Vec<(&str, &str)> = items
            .iter()
            .map(|l| (l.symbol.name.as_str(), l.symbol.kind.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("Geo", "module"),
                ("Point.norm", "function"),
                ("norm_zero", "theorem"),
                ("helper", "theorem"),
                ("hidden", "function"),
                ("instInhabited", "instance"),
                ("Point", "struct"),
                ("x", "field"),
                ("y", "field"),
                ("Shape", "class"),
                ("area", "field"),
                ("Color", "inductive"),
                ("red", "constructor"),
                ("green", "constructor"),
                ("choice", "axiom"),
                // Listed too, where they are: an example as itself, an
                // instance with no name by its class.
                ("example", "example"),
                ("Inhabited Point", "instance"),
            ],
            "{items:#?}"
        );
        let find = |name: &str| items.iter().find(|l| l.symbol.name == name).unwrap();
        let signature = |l: &Located| src[l.declaration.0..l.signature_end].trim_end().to_string();
        assert_eq!(
            signature(find("norm_zero")),
            "@[simp] theorem norm_zero : Point.norm 0 = 0"
        );
        assert_eq!(signature(find("hidden")), "private def hidden");
        assert_eq!(signature(find("Point")), "structure Point");
        assert_eq!(signature(find("example")), "example : 2 + 2 = 4");
        assert_eq!(
            find("Inhabited Point").symbol.line,
            src.lines()
                .position(|l| l.starts_with("instance :"))
                .unwrap()
                + 1
        );
    }

    /// A structure's custom constructor is its constructor, the field below
    /// it a field, and each name of `x y : Nat` a field.
    #[test]
    fn a_lean_structures_fields_are_read_as_written() {
        let src = "structure P where\n  mk ::\n  a : Nat\n  x y : Nat\n  f (n : Nat) : Nat\n  /-- The\n  fallback value -/\n  b : Nat := 0\n";
        let items = extract_located(src, "lean");
        let mut got: Vec<(&str, &str, usize)> = items
            .iter()
            .map(|l| {
                (
                    l.symbol.name.as_str(),
                    l.symbol.kind.as_str(),
                    l.symbol.line,
                )
            })
            .collect();
        got.sort_by_key(|g| (g.2, g.0));
        assert_eq!(
            got,
            [
                ("P", "struct", 1),
                ("mk", "constructor", 2),
                ("a", "field", 3),
                ("x", "field", 4),
                ("y", "field", 4),
                ("f", "field", 5),
                ("b", "field", 8)
            ]
        );
    }

    /// A string that runs on over lines holds its lines, whatever their
    /// first column: no new command starts in it.
    #[test]
    fn a_lean_string_over_lines_is_its_declarations() {
        let src = "def banner : String := \"first\nsecond line\nthird\"\n\ndef after : Nat := 1\n";
        let items = extract_located(src, "lean");
        let banner = find(&items, "banner");
        assert_eq!(
            (banner.symbol.line, banner.symbol.end_line),
            (1, 3),
            "{items:#?}"
        );
        assert_eq!(find(&items, "after").symbol.line, 5);
        assert!(
            !items.iter().any(|l| l.symbol.name == "second"),
            "{items:#?}"
        );
    }

    /// A declaration spans its `where` helpers and its `termination_by`,
    /// and the helpers are listed; a `def … where` of field values defines
    /// none. Notation, macros and syntax are listed by what they write.
    #[test]
    fn lean_attributes_with_a_comment_after_them_keep_their_declaration() {
        let src = "/-- The map. -/\n@[instance_reducible] -- Not `@[reducible]`: an embedding.\ndef toSubmodule : Nat := 1\n\n@[simp high + 1] -- first\nlemma l : True := trivial\n";
        let items = extract_located(src, "lean");
        let got: Vec<(&str, usize)> = items
            .iter()
            .map(|l| (l.symbol.name.as_str(), l.symbol.line))
            .collect();
        assert_eq!(got, [("toSubmodule", 3), ("l", 6)], "{items:#?}");
    }

    #[test]
    fn lean_universe_names_and_helper_docs_read_as_written() {
        let src = "def div.inductionOn.{u} {motive : Nat → Sort u} : Nat := 0\n\n\
                   def outer (n : Nat) : Nat := go n\nwhere\n  /--\n  Steps down,\n  ...\n  value.\n  -/\n  go (k : Nat) : Nat := k\n";
        let items = extract_located(src, "lean");
        let names: Vec<&str> = items.iter().map(|l| l.symbol.name.as_str()).collect();
        assert_eq!(names, ["div.inductionOn", "outer", "go"], "{items:#?}");
    }

    #[test]
    fn lean_where_helpers_and_notation_are_outlined() {
        let src = "def w1 (n : Nat) : Nat := go n 0\nwhere\n  go : Nat → Nat → Nat\n    | 0, acc => acc\n    | k + 1, acc => go k (acc + 1)\n  helper (x : Nat) : Nat := x\n\n\
                   def tm : Nat → Nat\n  | 0 => 0\n  | n + 1 => tm n\ntermination_by n => n\n\n\
                   def p : Nat × Nat where\n  fst := 1\n  snd := 2\n\n\
                   local notation \"⟪\" a \"⟫\" => a + 1\n\
                   infixl:65 \" +++ \" => Nat.add\n\
                   syntax (name := myTac) \"my_tac\" : tactic\n\
                   declare_syntax_cat clew_cmd\n";
        let items = extract_located(src, "lean");
        let at = |name: &str| {
            let l = find(&items, name);
            (l.symbol.kind.as_str(), l.symbol.line, l.symbol.end_line)
        };
        assert_eq!(at("w1"), ("function", 1, 6), "{items:#?}");
        assert_eq!(at("go"), ("function", 3, 5));
        assert_eq!(at("helper"), ("function", 6, 6));
        assert_eq!(at("tm"), ("function", 8, 11));
        assert!(!items.iter().any(|l| l.symbol.name == "fst"), "{items:#?}");
        assert_eq!(at("⟪"), ("macro", 17, 17));
        assert_eq!(at("+++"), ("macro", 18, 18));
        assert_eq!(at("myTac"), ("macro", 19, 19));
        assert_eq!(at("clew_cmd"), ("macro", 20, 20));
    }

    /// A `mutual` block written indented, as Lean's own sources write it:
    /// each of its declarations is listed. A namespace spans to its `end`,
    /// its declarations in it and named through it; a section names
    /// nothing, and a `mutual`'s `end` closes no namespace.
    #[test]
    fn lean_namespaces_and_mutual_blocks_hold_their_declarations() {
        let src = "namespace Clew.Parity\n\nmutual\n  def isEven : Nat → Bool\n    | 0 => true\n    | n + 1 => isOdd n\n  def isOdd : Nat → Bool\n    | 0 => false\n    | n + 1 => isEven n\nend\n\nnoncomputable section\ndef inSection : Nat := 1\nend\n\ntheorem after : isEven 0 = true := rfl\n\nend Clew.Parity\n\ndef top : Nat := 0\n";
        let items = extract_located(src, "lean");
        let at = |name: &str| {
            let l = find(&items, name);
            (l.symbol.kind.as_str(), l.symbol.line, l.symbol.end_line)
        };
        assert_eq!(at("isEven"), ("function", 4, 6), "{items:#?}");
        assert_eq!(at("isOdd"), ("function", 7, 9));
        assert_eq!(at("after"), ("theorem", 16, 16));
        let ns = find(&items, "Clew.Parity");
        assert_eq!(
            (ns.symbol.kind.as_str(), ns.symbol.line, ns.symbol.end_line),
            ("module", 1, 18)
        );
        let owners = lean_owners(src, &items);
        assert_eq!(owners.get(&4).map(String::as_str), Some("Clew.Parity"));
        assert_eq!(owners.get(&13).map(String::as_str), Some("Clew.Parity"));
        assert_eq!(owners.get(&16).map(String::as_str), Some("Clew.Parity"));
        assert_eq!(owners.get(&20), None, "past its end");
        assert_eq!(owners.get(&1), None, "the namespace itself is at the top");
        // An unclosed namespace runs to the file's end.
        let open = "namespace A\ndef f : Nat := 1\ndef g : Nat := 2\n";
        let items = extract_located(open, "lean");
        assert_eq!(find(&items, "A").symbol.end_line, 3);
        assert_eq!(
            lean_owners(open, &items).get(&3).map(String::as_str),
            Some("A")
        );
    }

    /// Mathlib's way of writing Lean: a command the grammar does not know
    /// (`assert_not_exists`), attributes with arguments, an instance's
    /// priority, notation. Read as one tree, the first swallowed the file and
    /// it had no outline; each command is read on its own, and every one of
    /// these is found, where it is.
    #[test]
    fn a_lean_command_the_grammar_cannot_read_costs_only_itself() {
        let src = "module\n\npublic import Mathlib.Order.Basic\n\n\
                   assert_not_exists MonoidWithZero DenselyOrdered\n\n\
                   variable {G : Type*} [Group G]\n\n\
                   @[to_additive (attr := simp)]\ntheorem inv_mul_cancel (a : G) : a⁻¹ * a = 1 :=\n  Group.inv_mul_cancel a\n\n\
                   @[to_additive, inherit_doc Foo.bar]\n\
                   instance (priority := 100) Group.toCancelMonoid : CancelMonoid G where\n  mul_right_cancel := fun a b c h ↦ by\n    simp\n\n\
                   theorem last : True := trivial\n";
        let items = extract_located(src, "lean");
        let got: Vec<(&str, &str, usize, usize)> = items
            .iter()
            .map(|l| {
                (
                    l.symbol.name.as_str(),
                    l.symbol.kind.as_str(),
                    l.symbol.line,
                    l.decl_line,
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("inv_mul_cancel", "theorem", 10, 9),
                ("Group.toCancelMonoid", "instance", 14, 13),
                ("last", "theorem", 18, 18),
            ],
            "{items:#?}"
        );
        let last = items.last().unwrap();
        assert_eq!(
            &src[last.declaration.0..last.declaration.1],
            "theorem last : True := trivial"
        );
    }

    /// Names as Mathlib and Mathematics in Lean write them: a dotted
    /// instance name, a name of a script letter, names with subscripts —
    /// each listed whole, and a structure's fields read past them.
    #[test]
    fn lean_names_are_listed_as_written_whatever_the_grammar_reads() {
        let src = "instance NeZero.one : NeZero (1 : Ordinal) :=\n  ⟨Ordinal.one_ne_zero⟩\n\n\
                   def 𝒪 : Sheaf CommRingCat X.toTopCat :=\n  X.sheaf\n\n\
                   instance (priority := 100) ContinuousSup.measurableSup₂ [Sup γ] : MeasurableSup₂ γ :=\n  ⟨x⟩\n\n\
                   structure Group₁ (α : Type*) where\n  mul : α → α → α\n\n\
                   structure Group₁Cat where\n  α : Type*\n  str : Group₁ α\n\n\
                   def iso₁ (h₁ : 𝕜 = 𝕜) : Nat := by\n  exact 1\n";
        let items = extract_located(src, "lean");
        let got: Vec<(&str, &str, usize)> = items
            .iter()
            .map(|l| {
                (
                    l.symbol.name.as_str(),
                    l.symbol.kind.as_str(),
                    l.symbol.line,
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("NeZero.one", "instance", 1),
                ("𝒪", "function", 4),
                ("ContinuousSup.measurableSup₂", "instance", 7),
                ("Group₁", "struct", 10),
                ("mul", "field", 11),
                ("Group₁Cat", "struct", 13),
                ("α", "field", 14),
                ("str", "field", 15),
                ("iso₁", "function", 17),
            ],
            "{items:#?}"
        );
    }

    /// Lean's comments nest: a module doc holding an example's doc, and a
    /// block of old code commented out with its docs, are comments to their
    /// end, and nothing in them is outlined. A structure whose `extends`
    /// ends its line goes on at the first column below it.
    #[test]
    fn lean_nested_comments_and_a_parent_below_extends_are_read_whole() {
        let src = "/-!\n# Set-like\n```\n/-- Copy. -/\nprotected def copy (p : X) : X := p\n```\n-/\n\n\
                   /-\n/-! ### Old prover -/\n/-- A helper. -/\ndef Helper (n : ℕ) : Prop := True\n-/\n\n\
                   structure OrderPresMonoidHom (M N : Type) extends\nMonoidHom₁ M N, OrderPresHom M N\n\n\
                   def after : Nat := 1\n";
        let items = extract_located(src, "lean");
        let got: Vec<(&str, usize, usize)> = items
            .iter()
            .map(|l| (l.symbol.name.as_str(), l.symbol.line, l.symbol.end_line))
            .collect();
        assert_eq!(
            got,
            [("OrderPresMonoidHom", 15, 16), ("after", 18, 18)],
            "{items:#?}"
        );
    }

    /// A real folder of Lean, its outlines set against what its lines
    /// declare (LEAN_PROBE_DIR): each declaration line the outline lists
    /// nothing at, each file slower than a second, and with LEAN_PROBE_DUMP
    /// every entry.
    #[test]
    #[ignore = "a look at the outlines of a real folder of Lean (LEAN_PROBE_DIR)"]
    fn probe_the_lean_outlines_of_a_folder() {
        let Ok(dir) = std::env::var("LEAN_PROBE_DIR") else {
            return;
        };
        let dump = std::env::var("LEAN_PROBE_DUMP").is_ok();
        let mut stack = vec![std::path::PathBuf::from(dir)];
        let (mut files, mut declared, mut missed) = (0, 0, 0);
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().and_then(|e| e.to_str()) != Some("lean") {
                    continue;
                }
                let Ok(src) = std::fs::read_to_string(&path) else {
                    continue;
                };
                files += 1;
                if let Ok(needle) = std::env::var("LEAN_PROBE_ERRORS") {
                    // How many commands the grammar cannot read, and how
                    // many of those hold `needle`.
                    let mut parser = tree_sitter::Parser::new();
                    parser.set_language(&Lang::Lean.grammar()).unwrap();
                    for range in crate::lean::commands(&src) {
                        // As the highlighter reads it with LEAN_PROBE_HIGHLIGHTABLE.
                        let command = match std::env::var("LEAN_PROBE_HIGHLIGHTABLE") {
                            Ok(_) => crate::lean::highlightable(&src[range]),
                            Err(_) => crate::lean::readable(&src[range]),
                        };
                        let tree = parser.parse(command.as_bytes(), None).unwrap();
                        let holds = !needle.is_empty() && command.contains(needle.as_str());
                        // The first error's text, to tell what the grammar
                        // misses most.
                        let mut cursor = tree.walk();
                        let mut first = None;
                        'walk: loop {
                            let node = cursor.node();
                            if node.is_error() || node.is_missing() {
                                let text = &command[node.byte_range()];
                                let cut: String = text.chars().take(24).collect();
                                first = Some(cut.replace('\n', "⏎"));
                                break;
                            }
                            if node.has_error() && cursor.goto_first_child() {
                                continue;
                            }
                            while !cursor.goto_next_sibling() {
                                if !cursor.goto_parent() {
                                    break 'walk;
                                }
                            }
                        }
                        println!(
                            "command error={} holds={holds} first={}",
                            tree.root_node().has_error(),
                            first.unwrap_or_default()
                        );
                    }
                }
                let started = std::time::Instant::now();
                let items = extract_located(&src, "lean");
                if started.elapsed().as_secs_f64() > 1.0 {
                    println!("slow {:?} {}", started.elapsed(), path.display());
                }
                // Each declaration with a `/-- … -/` right above it (its
                // attributes aside) has that doc.
                let docs = crate::docs::extract_located(&src, "lean", &items);
                let lines: Vec<&str> = src.lines().collect();
                for l in &items {
                    if matches!(l.symbol.kind.as_str(), "field" | "constructor" | "module") {
                        continue;
                    }
                    let mut at = l.decl_line.saturating_sub(1);
                    while at > 0 && lines[at - 1].trim().is_empty() {
                        at -= 1;
                    }
                    if at == 0 || !lines[at - 1].trim_end().ends_with("-/") {
                        continue;
                    }
                    let mut open = at - 1;
                    while open > 0 && !lines[open].trim_start().starts_with("/-") {
                        open -= 1;
                    }
                    if lines[open].trim_start().starts_with("/--")
                        && !docs.contains_key(&l.symbol.line)
                    {
                        println!(
                            "undocumented {}:{} {}",
                            path.display(),
                            l.symbol.line,
                            l.symbol.name
                        );
                    }
                }
                if dump {
                    for l in &items {
                        println!(
                            "{}:{}-{} {} [{}] decl {}",
                            path.display(),
                            l.symbol.line,
                            l.symbol.end_line,
                            l.symbol.name,
                            l.symbol.kind,
                            l.decl_line
                        );
                    }
                }
                let mut depth = 0usize;
                for (i, line) in src.lines().enumerate() {
                    let opened = depth;
                    for (j, _) in line.match_indices("/-") {
                        if !line[..j].contains("--") {
                            depth += 1;
                        }
                    }
                    depth = depth.saturating_sub(line.matches("-/").count());
                    if opened > 0 {
                        continue;
                    }
                    let Some(head) = crate::lean::head(line) else {
                        continue;
                    };
                    if head.kind == "macro" || head.kind == "example" {
                        continue;
                    }
                    declared += 1;
                    let name = &line[head.name.clone()];
                    let listed = items.iter().any(|l| {
                        l.symbol.line == i + 1
                            && (l.symbol.name.ends_with(name) || name.ends_with(&l.symbol.name))
                    });
                    if !listed {
                        missed += 1;
                        println!("missed {}:{} {}", path.display(), i + 1, line.trim());
                    }
                }
            }
        }
        println!("files {files} declarations {declared} missed {missed}");
    }

    #[test]
    fn junit_annotations_mark_java_tests() {
        let src = "class T {\n  @Test\n  void checks() {}\n  @ParameterizedTest @ValueSource(ints = {1})\n  void many(int x) {}\n  void helper() {}\n}\n";
        let lines: Vec<&str> = src.lines().collect();
        let items = extract(src, "java");
        let line = |n: &str| items.iter().find(|s| s.name == n).unwrap().line;
        assert!(is_test_fn(&lines, line("checks"), "checks", "java"));
        assert!(is_test_fn(&lines, line("many"), "many", "java"));
        assert!(!is_test_fn(&lines, line("helper"), "helper", "java"));
    }
}

/// The outlines of the languages clew reads with grammars of their own —
/// PHP, Ruby, C#, Erlang, Haskell and Zig — over one sample file each.
#[cfg(test)]
mod language_tests {
    use super::*;

    fn outline(source: &str, lang: &str) -> Vec<(String, String, usize, usize)> {
        extract(source, lang)
            .into_iter()
            .map(|s| (s.kind, s.name, s.line, s.end_line))
            .collect()
    }

    fn has(items: &[(String, String, usize, usize)], kind: &str, name: &str, line: usize) -> bool {
        items
            .iter()
            .any(|(k, n, l, _)| k == kind && n == name && *l == line)
    }

    /// Each kind of declaration under its own kind: PHP's methods are
    /// methods, its traits traits, its enums and cases there; C#'s
    /// namespaces, properties, structs, enums and records too.
    #[test]
    fn php_and_csharp_declarations_are_outlined_by_kind() {
        let php = outline(include_str!("../tests/fixtures/langs/a.php"), "php");
        for (kind, name, line) in [
            ("module", "App\\Models", 2),
            ("class", "Item", 9),
            ("field", "cost", 11),
            ("method", "price", 14),
            ("method", "name", 19),
            ("interface", "Priced", 22),
            ("trait", "HasName", 23),
            ("enum", "Kind", 24),
            ("constant", "A", 24),
            ("function", "helper", 26),
        ] {
            assert!(has(&php, kind, name, line), "php {kind} {name}: {php:?}");
        }
        let cs = outline(include_str!("../tests/fixtures/langs/a.cs"), "csharp");
        for (kind, name, line) in [
            ("module", "Shop.Models", 3),
            ("class", "Item", 6),
            ("property", "Cost", 8),
            ("method", "Price", 13),
            ("method", "Helper", 19),
            ("interface", "IPriced", 22),
            ("enum", "Kind", 23),
            ("class", "Money", 24),
            ("struct", "Point", 25),
        ] {
            assert!(has(&cs, kind, name, line), "csharp {kind} {name}: {cs:?}");
        }
    }

    /// Ruby's modules, classes and methods (`def self.x` among them), and
    /// Zig's containers, their fields and methods, free functions and tests.
    #[test]
    fn ruby_and_zig_declarations_are_outlined() {
        let rb = outline(include_str!("../tests/fixtures/langs/a.rb"), "ruby");
        for (kind, name, line) in [
            ("module", "Shop", 5),
            ("class", "Item", 7),
            ("method", "price", 11),
            ("method", "build", 15),
        ] {
            assert!(has(&rb, kind, name, line), "ruby {kind} {name}: {rb:?}");
        }
        let zig = outline(include_str!("../tests/fixtures/langs/a.zig"), "zig");
        for (kind, name, line) in [
            ("struct", "Item", 6),
            ("field", "cost", 9),
            ("method", "price", 12),
            ("enum", "Kind", 17),
            ("union", "U", 18),
            ("function", "total", 21),
            ("test", "total", 27),
        ] {
            assert!(has(&zig, kind, name, line), "zig {kind} {name}: {zig:?}");
        }
        assert!(
            !has(&zig, "function", "price", 12),
            "a method is not also a function"
        );
    }

    /// A function written as several clauses (Erlang) or equations (Haskell)
    /// is ONE item, running to its last — but Erlang's same name at another
    /// arity is another function.
    #[test]
    fn a_functions_clauses_are_one_item() {
        let erl = outline(include_str!("../tests/fixtures/langs/a.erl"), "erlang");
        let prices: Vec<_> = erl.iter().filter(|(_, n, _, _)| n == "price").collect();
        assert_eq!(prices.len(), 1, "{erl:?}");
        assert_eq!((prices[0].2, prices[0].3), (14, 15));
        for (kind, name, line) in [
            ("module", "shop", 2),
            ("struct", "item", 6),
            ("type", "money", 7),
            ("macro", "TAX", 8),
            ("function", "total", 17),
        ] {
            assert!(has(&erl, kind, name, line), "erlang {kind} {name}: {erl:?}");
        }
        // A clause matching a record (`State=#state{in_state=PS}`) is one
        // of them still: a pattern's and an update's fields are no
        // definitions of fields, only the `-record`'s.
        let records = outline(
            "-record(state, {in_state, opts = #{}}).\n\nparse(<< $\\s, Rest/bits >>, S) ->\n\tparse(Rest, S);\nparse(Buffer, State=#state{opts=Opts, in_state=PS}) ->\n\tState#state{in_state=PS#ps{buffer=Buffer}}.\n",
            "erlang",
        );
        let parses: Vec<_> = records.iter().filter(|(_, n, _, _)| n == "parse").collect();
        assert_eq!(parses.len(), 1, "{records:?}");
        assert_eq!((parses[0].2, parses[0].3), (3, 6));
        let fields: Vec<(&str, usize)> = records
            .iter()
            .filter(|(k, _, _, _)| k == "field")
            .map(|(_, n, l, _)| (n.as_str(), *l))
            .collect();
        assert_eq!(fields, [("in_state", 1), ("opts", 1)], "{records:?}");
        let arities = outline("f(A) -> A.\nf(A, B) -> A + B.\nf(A, _) -> A.\n", "erlang");
        let fs: Vec<(usize, usize)> = arities
            .iter()
            .filter(|(_, n, _, _)| n == "f")
            .map(|(_, _, l, e)| (*l, *e))
            .collect();
        assert_eq!(fs, [(1, 1), (2, 3)], "f/1 and f/2: {arities:?}");

        let hs = outline(
            &format!(
                "{}fact :: Int -> Int\nfact 0 = 1\nfact n = n * fact (n - 1)\n",
                include_str!("../tests/fixtures/langs/a.hs")
            ),
            "haskell",
        );
        for (kind, name, line) in [
            ("type", "Item", 9),
            ("constructor", "Item", 9),
            ("field", "cost", 9),
            ("type", "Money", 11),
            ("type", "Name", 13),
            ("class", "Priced", 16),
            ("method", "priceOf", 17),
            ("function", "price", 24),
        ] {
            assert!(has(&hs, kind, name, line), "haskell {kind} {name}: {hs:?}");
        }
        let facts: Vec<_> = hs.iter().filter(|(_, n, _, _)| n == "fact").collect();
        assert_eq!(facts.len(), 1, "{hs:?}");
        assert_eq!((facts[0].2, facts[0].3), (26, 27));
        // An instance's method is in it, under a heading saying whose.
        assert!(has(&hs, "method", "priceOf", 20), "{hs:?}");
        let blocks = haskell_instance_blocks(
            "module M where\ninstance Priced Item where\n  priceOf = cost\ninstance\n  (Priced a) => Priced (Maybe a)\n  where\n    priceOf = maybe 0 priceOf\nderiving instance Show Item\n",
        );
        let heads: Vec<(usize, usize, &str, &str)> = blocks
            .iter()
            .map(|b| (b.line, b.end_line, b.label.as_str(), b.kind))
            .collect();
        assert_eq!(
            heads,
            [
                (2, 3, "Priced Item", "instance"),
                (4, 7, "Priced (Maybe a)", "instance")
            ]
        );
    }

    /// Swift: types and their members, an extension's under the type it
    /// extends, a protocol's requirements with no body, a computed
    /// property a method read as one, `init`/`deinit`/`subscript` and
    /// operators by their keyword or sign; what is `private` or
    /// `fileprivate` its file's alone; XCTest's and Swift Testing's tests,
    /// and `main` the entry.
    #[test]
    fn swift_outline() {
        let src = include_str!("../tests/fixtures/langs/a.swift");
        let swift = outline(src, "swift");
        for (kind, name, line) in [
            ("interface", "Priced", 10),
            ("method", "price", 11),
            ("property", "name", 12),
            ("impl", "Priced", 15),
            ("method", "double", 17),
            ("enum", "Kind", 21),
            ("variant", "food", 22),
            ("variant", "tool", 22),
            ("variant", "gift", 23),
            ("method", "taxed", 25),
            ("struct", "Item", 28),
            ("property", "cents", 30),
            ("method", "init", 32),
            ("method", "price", 37),
            ("method", "free", 39),
            ("class", "Cart", 42),
            ("property", "items", 43),
            ("method", "count", 44),
            ("property", "owner", 48),
            ("method", "init", 52),
            ("method", "deinit", 54),
            ("method", "subscript", 56),
            ("method", "add", 58),
            ("method", "total", 60),
            ("class", "GiftCart", 65),
            ("method", "add", 66),
            ("type", "Money", 71),
            ("impl", "Item", 73),
            ("method", "description", 74),
            ("method", "+", 76),
            ("class", "Ledger", 81),
            ("method", "record", 84),
            ("function", "rounded", 89),
            ("method", "testAdd", 92),
            ("struct", "ShopSuite", 99),
            ("method", "freeIsFree", 100),
            ("struct", "Shop", 106),
            ("method", "main", 108),
        ] {
            assert!(
                has(&swift, kind, name, line),
                "swift {kind} {name}: {swift:?}"
            );
        }
        assert!(
            !swift.iter().any(|(_, n, _, _)| n == "cart"),
            "a function's locals: {swift:?}"
        );
        let located = extract_located(src, "swift");
        let of = |name: &str, line: usize| {
            located
                .iter()
                .find(|l| l.symbol.name == name && l.symbol.line == line)
                .unwrap_or_else(|| panic!("no {name} at {line}"))
        };
        // A requirement declares; a conforming type's method defines.
        assert!(of("price", 11).body.is_none());
        assert_eq!(of("price", 37).body, Some((37, 37)));
        assert_eq!(of("count", 44).symbol.end_line, 47);
        assert!(of("count", 44).accessed && !of("owner", 48).accessed);
        assert!(of("rounded", 89).internal && of("entries", 82).internal);
        assert!(!of("record", 84).internal);
        // Members are their type's.
        let cart = of("Cart", 42);
        for (name, line) in [
            ("items", 43),
            ("init", 52),
            ("subscript", 56),
            ("total", 60),
        ] {
            let member = of(name, line);
            assert!(
                cart.declaration.0 <= member.owner.scope.0
                    && member.owner.scope.1 <= cart.declaration.1,
                "{name} in its class"
            );
        }
        let lines: Vec<&str> = src.lines().collect();
        let entries = EntryPoints::new(&lines, "swift", "Tests/ShopTests/a.swift");
        assert!(entries.is_test(92, "testAdd"));
        assert!(entries.is_test(100, "freeIsFree"));
        assert!(!entries.is_test(58, "add"));
        assert_eq!(
            entries.kind_of(108, "main", "method"),
            Some(EntryKind::Main)
        );
        assert_eq!(entries.kind_of(58, "add", "method"), None);
    }

    /// Dafny's outline: its modules, datatypes with their constructors,
    /// type synonyms and newtypes, constants, functions and predicates,
    /// lemmas (a theorem, as Lean's are), traits and classes with their
    /// fields and methods — a constructor without a name by its keyword,
    /// a trait's method without a body as a declaration. Each member
    /// belongs to its class, not to the module around it. A `{:test}`
    /// method is a test, `Main` the program's entry.
    #[test]
    fn dafny_outline() {
        let src = include_str!("../tests/fixtures/langs/a.dfy");
        let dfy = outline(src, "dafny");
        for (kind, name, line) in [
            ("module", "Shop", 4),
            ("enum", "Kind", 9),
            ("variant", "Food", 9),
            ("variant", "Tool", 9),
            ("enum", "Line", 11),
            ("enum", "Order", 14),
            ("type", "Money", 16),
            ("type", "Cents", 18),
            ("constant", "Rate", 20),
            ("function", "Total", 23),
            ("function", "Cheap", 29),
            ("theorem", "TotalAppend", 35),
            ("trait", "Pricing", 46),
            ("method", "Price", 47),
            ("class", "Checkout", 50),
            ("field", "count", 51),
            ("constant", "rate", 52),
            ("method", "constructor", 54),
            ("method", "Price", 61),
            ("method", "Pay", 65),
            ("function", "TestTotal", 74),
            ("function", "Main", 79),
        ] {
            assert!(has(&dfy, kind, name, line), "dafny {kind} {name}: {dfy:?}");
        }
        assert!(
            !dfy.iter().any(|(_, n, _, _)| n == "due" || n == "c"),
            "a method's locals: {dfy:?}"
        );
        let located = extract_located(src, "dafny");
        let of = |name: &str, line: usize| {
            located
                .iter()
                .find(|l| l.symbol.name == name && l.symbol.line == line)
                .unwrap_or_else(|| panic!("no {name} at {line}"))
        };
        // A function's lines are its whole declaration, its
        // specification too.
        assert_eq!(of("Total", 23).symbol.end_line, 27);
        assert_eq!(of("TotalAppend", 35).symbol.end_line, 44);
        // A trait's method with no body declares; the class's defines.
        assert!(of("Price", 47).body.is_none());
        assert!(of("Price", 61).body.is_some());
        // Members are their class's.
        let class = of("Checkout", 50);
        for (name, line) in [
            ("count", 51),
            ("constructor", 54),
            ("Price", 61),
            ("Pay", 65),
        ] {
            let member = of(name, line);
            assert!(
                class.declaration.0 <= member.owner.scope.0
                    && member.owner.scope.1 <= class.declaration.1,
                "{name} in its class"
            );
        }
        assert_ne!(of("Main", 79).owner.scope, of("Pay", 65).owner.scope);
        // Tests and the entry.
        let lines: Vec<&str> = src.lines().collect();
        let entries = EntryPoints::new(&lines, "dafny", "a.dfy");
        assert!(entries.is_test(74, "TestTotal"));
        assert!(!entries.is_test(79, "Main"));
        assert!(!entries.is_test(23, "Total"));
        assert_eq!(
            entries.kind_of(79, "Main", "function"),
            Some(EntryKind::Main)
        );
        assert_eq!(entries.kind_of(65, "Pay", "method"), None);
        // An attribute says so too, wherever the name: `{:main}`, and the
        // newer `@Test` on the line above.
        let other =
            "method {:main} Start() { }\n@Test\nmethod Checks() { }\nmethod {:testing} Not() { }\n";
        let lines: Vec<&str> = other.lines().collect();
        let entries = EntryPoints::new(&lines, "dafny", "b.dfy");
        assert_eq!(
            entries.kind_of(1, "Start", "function"),
            Some(EntryKind::Main)
        );
        assert!(entries.is_test(3, "Checks"));
        assert!(!entries.is_test(4, "Not"));
    }

    /// Solidity's outline: contracts as classes, interfaces, libraries as
    /// modules, structs and their fields, enums and their values, events,
    /// errors, a user-defined value type, constants, state variables,
    /// functions free and member, modifiers, constructors and `receive`;
    /// an interface's functions have no body. Foundry's tests are a test
    /// file's `test…` and `invariant…` functions; what a transaction can
    /// call is an entry.
    #[test]
    fn solidity_outline() {
        let src = include_str!("../tests/fixtures/langs/a.sol");
        let sol = outline(src, "solidity");
        for (kind, name, line) in [
            ("type", "Shares", 7),
            ("constant", "FEE_BPS", 10),
            ("error", "Unauthorized", 13),
            ("function", "feeOf", 16),
            ("interface", "IVault", 21),
            ("event", "Deposited", 22),
            ("method", "deposit", 25),
            ("class", "Owned", 31),
            ("field", "owner", 32),
            ("method", "constructor", 34),
            ("method", "onlyOwner", 38),
            ("module", "Ledger", 48),
            ("struct", "Entry", 49),
            ("field", "who", 50),
            ("method", "total", 54),
            ("class", "Vault", 65),
            ("enum", "State", 68),
            ("constant", "Open", 68),
            ("field", "balances", 72),
            ("method", "constructor", 74),
            ("method", "withdraw", 91),
            ("method", "receive", 104),
            ("class", "VaultTest", 109),
            ("method", "test_Deposit", 116),
        ] {
            assert!(
                has(&sol, kind, name, line),
                "solidity {kind} {name}: {sol:?}"
            );
        }
        let located = extract_located(src, "solidity");
        let of = |name: &str, line: usize| {
            located
                .iter()
                .find(|l| l.symbol.name == name && l.symbol.line == line)
                .unwrap_or_else(|| panic!("no {name} at {line}"))
        };
        assert!(of("deposit", 25).body.is_none(), "an interface's");
        assert!(of("deposit", 77).body.is_some());
        assert_eq!(of("withdraw", 91).symbol.end_line, 94);
        let lines: Vec<&str> = src.lines().collect();
        let tests = EntryPoints::new(&lines, "solidity", "test/Vault.t.sol");
        for (line, name) in [
            (116, "test_Deposit"),
            (121, "testFuzz_Fee"),
            (125, "invariant_Open"),
        ] {
            assert!(tests.is_test(line, name), "{name}");
        }
        assert!(!tests.is_test(112, "setUp"));
        assert!(
            !EntryPoints::new(&lines, "solidity", "src/Vault.sol").is_test(116, "test_Deposit")
        );
        let entries = EntryPoints::new(&lines, "solidity", "src/Vault.sol");
        assert_eq!(
            entries.kind_of(91, "withdraw", "method"),
            Some(EntryKind::Route)
        );
        assert_eq!(
            entries.kind_of(104, "receive", "method"),
            Some(EntryKind::Handler)
        );
        assert_eq!(
            entries.kind_of(100, "_open", "method"),
            None,
            "an internal function"
        );
        assert_eq!(
            entries.kind_of(16, "feeOf", "function"),
            None,
            "a free function"
        );
        assert_eq!(
            tests.kind_of(112, "setUp", "method"),
            Some(EntryKind::Handler)
        );
    }

    /// Lua's outline: a file's tables, a table made a class (`T.__index =
    /// T`, `setmetatable({}, { __index = Base })`) a class, the returned one
    /// its module; `function T.f` and `T:m` its functions and methods, a
    /// table constructor's functions its; a `local` the file's own. A
    /// LuaUnit `TestX:testY` in a file loading `luaunit` is a test.
    #[test]
    fn lua_outline() {
        let src = include_str!("../tests/fixtures/langs/a.lua");
        let lua = outline(src, "lua");
        for (kind, name, line) in [
            ("module", "M", 10),
            ("class", "Item", 18),
            ("function", "new", 25),
            ("method", "total", 32),
            ("class", "Food", 37),
            ("method", "total", 47),
            ("class", "Cart", 51),
            ("method", "add", 58),
            ("method", "sum", 65),
            ("function", "describe", 76),
            ("function", "checkout", 82),
            ("function", "show", 83),
            ("method", "testSum", 93),
            ("function", "main", 98),
        ] {
            assert!(has(&lua, kind, name, line), "lua {kind} {name}: {lua:?}");
        }
        assert!(
            !lua.iter()
                .any(|(_, n, _, _)| matches!(n.as_str(), "item" | "self" | "count" | "banner")),
            "a function's locals: {lua:?}"
        );
        let located = extract_located(src, "lua");
        let of = |name: &str, line: usize| {
            located
                .iter()
                .find(|l| l.symbol.name == name && l.symbol.line == line)
                .unwrap_or_else(|| panic!("no {name} at {line}"))
        };
        assert_eq!(of("sum", 65).symbol.end_line, 74);
        assert_eq!(of("new", 25).owner.member_of.as_deref(), Some("Item"));
        assert_eq!(of("total", 47).owner.member_of.as_deref(), Some("Food"));
        assert_eq!(
            of("checkout", 82).owner.member_of.as_deref(),
            Some("handlers")
        );
        assert_eq!(of("main", 98).owner.member_of.as_deref(), Some("M"));
        assert!(of("describe", 76).internal, "a local function");
        assert!(!of("main", 98).internal);
        let lines: Vec<&str> = src.lines().collect();
        let entries = EntryPoints::new(&lines, "lua", "a.lua");
        assert!(entries.is_test(93, "testSum"));
        assert!(!entries.is_test(65, "sum"));
        assert_eq!(
            entries.kind_of(98, "main", "function"),
            Some(EntryKind::Main)
        );
    }

    /// Kotlin's, Scala's and Elixir's outlines: each declaration by its
    /// kind, a class's or a file's properties but no function's locals,
    /// Elixir's macros and types; an Elixir function's clauses are one
    /// item, and the same name at another arity another.
    #[test]
    fn kotlin_scala_and_elixir_outlines() {
        let kt = outline(include_str!("../tests/fixtures/langs/a.kt"), "kotlin");
        for (kind, name, line) in [
            ("module", "com.example.shop", 1),
            ("class", "Order", 8),
            ("interface", "Pricing", 10),
            ("function", "price", 11),
            ("enum", "Status", 14),
            ("constant", "NEW", 14),
            ("class", "Registry", 16),
            ("property", "names", 17),
            ("class", "Checkout", 20),
            ("property", "rate", 21),
            ("class", "Factory", 28),
            ("type", "Money", 33),
            ("function", "main", 35),
        ] {
            assert!(has(&kt, kind, name, line), "kotlin {kind} {name}: {kt:?}");
        }
        assert!(
            !kt.iter().any(|(_, n, _, _)| n == "base" || n == "c"),
            "a function's locals: {kt:?}"
        );
        let scala = outline(include_str!("../tests/fixtures/langs/a.scala"), "scala");
        for (kind, name, line) in [
            ("class", "Order", 15),
            ("interface", "Pricing", 17),
            ("function", "price", 18),
            ("enum", "Status", 21),
            ("class", "Registry", 24),
            ("property", "names", 25),
            ("class", "Checkout", 28),
            ("property", "rate", 29),
            ("type", "Money", 36),
            ("function", "run", 38),
        ] {
            assert!(
                has(&scala, kind, name, line),
                "scala {kind} {name}: {scala:?}"
            );
        }
        assert!(!scala.iter().any(|(_, n, _, _)| n == "base"), "{scala:?}");
        let ex = outline(include_str!("../tests/fixtures/langs/a.ex"), "elixir");
        for (kind, name, line) in [
            ("module", "Shop.Checkout", 1),
            ("type", "money", 11),
            ("function", "price", 20),
            ("function", "round_to", 25),
            ("function", "secret", 27),
            ("macro", "twice", 29),
        ] {
            assert!(has(&ex, kind, name, line), "elixir {kind} {name}: {ex:?}");
        }
        let clauses = outline(
            "defmodule M do\n  def f(0), do: 1\n  def f(n), do: n * f(n - 1)\n  def f(a, b), do: a + b\nend\n",
            "elixir",
        );
        let fs: Vec<(usize, usize)> = clauses
            .iter()
            .filter(|(_, n, _, _)| n == "f")
            .map(|(_, _, l, e)| (*l, *e))
            .collect();
        assert_eq!(fs, [(2, 3), (4, 4)], "f/1 and f/2: {clauses:?}");
    }

    /// Tests by each language's convention: PHPUnit's `test*` and `@test`,
    /// Minitest's `test_*`, EUnit's `*_test`, C#'s test attributes.
    #[test]
    fn tests_are_told_apart_by_each_languages_convention() {
        let php = "<?php\nclass T {\n  public function testA() {}\n  /** @test */\n  public function b() {}\n  public function c() {}\n}\n";
        let lines: Vec<&str> = php.lines().collect();
        assert!(is_test_fn(&lines, 3, "testA", "php"));
        assert!(is_test_fn(&lines, 5, "b", "php"));
        assert!(!is_test_fn(&lines, 6, "c", "php"));
        let cs = "class T {\n  [Fact]\n  public void A() {}\n  [Theory, InlineData(1)]\n  public void B(int x) {}\n  public void C() {}\n}\n";
        let lines: Vec<&str> = cs.lines().collect();
        assert!(is_test_fn(&lines, 3, "A", "csharp"));
        assert!(is_test_fn(&lines, 5, "B", "csharp"));
        assert!(!is_test_fn(&lines, 6, "C", "csharp"));
        let none: Vec<&str> = Vec::new();
        assert!(is_test_fn(&none, 1, "test_price", "ruby"));
        assert!(is_test_fn(&none, 1, "price_test", "erlang"));
        assert!(!is_test_fn(&none, 1, "price", "erlang"));
    }

    /// A Rust file's `impl` blocks, each with what it says — whose they
    /// are, and the trait, negative ones too — and where it runs, one in a
    /// function's body and one in an inline module among them.
    #[test]
    fn a_rust_files_impl_blocks_say_whose_they_are() {
        let src = "struct Point;\n\
                   impl Point {\n    fn new() -> Self { Point }\n}\n\
                   impl std::fmt::Display for Point {\n    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {\n        Ok(())\n    }\n}\n\
                   impl<T: Clone>\n    From<Vec<T>> for Point {\n    fn from(_: Vec<T>) -> Self { Point }\n}\n\
                   impl !Send for Point {}\n\
                   mod inner {\n    struct Q;\n    impl Q {}\n}\n\
                   fn f() {\n    struct L;\n    impl L { fn g(&self) {} }\n}\n";
        let blocks = rust_impl_blocks(src);
        let seen: Vec<(&str, usize, usize)> = blocks
            .iter()
            .map(|b| (b.label.as_str(), b.line, b.end_line))
            .collect();
        assert_eq!(
            seen,
            [
                ("Point", 2, 4),
                ("Display for Point", 5, 9),
                ("From<Vec<T>> for Point", 10, 13),
                ("!Send for Point", 14, 14),
                ("Q", 17, 17),
                ("L", 21, 21),
            ]
        );
        assert!(rust_impl_blocks("").is_empty());
        assert_eq!(unqualified("Vec<crate::a::Item>"), "Vec<Item>");
        assert_eq!(
            unqualified("<T as core::ops::Add>::Output"),
            "<T as Add>::Output"
        );
    }
}

#[cfg(test)]
mod test_block_outline_tests {
    /// A test's or a group's `(line, end_line, kind, name)`.
    type Row = (usize, usize, String, String);

    /// Each row of `src`'s outline read as `key` that is a test or a group
    /// of tests.
    fn tests(src: &str, key: &str) -> Vec<Row> {
        super::extract(src, key)
            .into_iter()
            .filter(|s| matches!(s.kind.as_str(), "test" | "suite"))
            .map(|s| (s.line, s.end_line, s.kind, s.name))
            .collect()
    }

    fn row(line: usize, end: usize, kind: &str, name: &str) -> Row {
        (line, end, kind.to_string(), name.to_string())
    }

    /// A test file's outline holds its tests and their groups, in every
    /// language whose tests are blocks a runner's call opens, each titled
    /// as its runner says it (no quotes) and spanning its block: ExUnit's,
    /// RSpec's, MUnit's and ScalaTest's, Kotest's, package:test's, hspec's,
    /// Zig's (a declaration's test too), GoogleTest's (`Suite.Name`, no
    /// longer a function `TEST`) and Catch2's.
    #[test]
    fn each_languages_test_blocks_are_tests() {
        let cases: &[(&str, &str, Vec<Row>)] = &[
            (
                "elixir",
                "defmodule CartTest do\n  describe \"cart\" do\n    test \"adds\" do\n      :ok\n    end\n  end\n  test \"breaks\", %{x: _} do\n    :ok\n  end\nend\n",
                vec![
                    row(2, 6, "suite", "cart"),
                    row(3, 5, "test", "adds"),
                    row(7, 9, "test", "breaks"),
                ],
            ),
            (
                "ruby",
                "RSpec.describe Cart do\n  context 'when empty' do\n    it 'adds' do\n      x\n    end\n  end\nend\n",
                vec![
                    row(1, 7, "suite", "Cart"),
                    row(2, 6, "suite", "when empty"),
                    row(3, 5, "test", "adds"),
                ],
            ),
            (
                "scala",
                "class S extends AnyFunSpec {\n  describe(\"Cart\") {\n    it(\"adds\") {\n      x\n    }\n  }\n  test(\"breaks\") {\n    y\n  }\n}\n",
                vec![
                    row(2, 6, "suite", "Cart"),
                    row(3, 5, "test", "adds"),
                    row(7, 9, "test", "breaks"),
                ],
            ),
            (
                "kotlin",
                "class T : FunSpec({\n  context(\"cart\") {\n    test(\"adds\") {\n      x()\n    }\n  }\n})\n",
                vec![row(2, 6, "suite", "cart"), row(3, 5, "test", "adds")],
            ),
            (
                "dart",
                "void main() {\n  group('cart', () {\n    test('adds', () {\n      x();\n    });\n  });\n}\n",
                vec![row(2, 6, "suite", "cart"), row(3, 5, "test", "adds")],
            ),
            (
                "haskell",
                "spec :: Spec\nspec = describe \"Cart\" $ do\n  it \"adds\" $ x `shouldBe` 1\n  it \"breaks\" (y `shouldBe` 2)\n",
                vec![
                    row(2, 4, "suite", "Cart"),
                    row(3, 3, "test", "adds"),
                    row(4, 4, "test", "breaks"),
                ],
            ),
            (
                "zig",
                "test \"adds\" {\n    x();\n}\ntest add {\n    y();\n}\n",
                vec![row(1, 3, "test", "adds"), row(4, 6, "test", "add")],
            ),
            // Blood's, and a property's (`prop`), by their titles.
            (
                "blood",
                "namespace a\n\ntest \"adds\" {\n    assert 1 + 1 == 2\n}\n\nprop \"sums either way\" (x: u64, y: u64) {\n    assert x + y == y + x\n}\n",
                vec![
                    row(3, 5, "test", "adds"),
                    row(7, 9, "test", "sums either way"),
                ],
            ),
            (
                "cpp",
                "TEST(Cart, Adds) {\n  x();\n}\nTEST_F(CartF, Breaks) {\n  y();\n}\nTEST_CASE(\"catches\", \"[cart]\") {\n  z();\n}\n",
                vec![
                    row(1, 3, "test", "Cart.Adds"),
                    row(4, 6, "test", "CartF.Breaks"),
                    row(7, 9, "test", "catches"),
                ],
            ),
        ];
        for (key, src, want) in cases {
            assert_eq!(&tests(src, key), want, "{key}");
        }
        // GoogleTest's macro is no function of the file's.
        assert!(
            !super::extract("TEST(Cart, Adds) {\n  x();\n}\n", "cpp")
                .iter()
                .any(|s| s.name == "TEST"),
        );
    }
}

#[cfg(test)]
mod frontend_outline_tests {
    /// Each outline entry of `src` read as `key`: (line, kind, name).
    fn outline(src: &str, key: &str) -> Vec<(usize, String, String)> {
        super::extract(src, key)
            .into_iter()
            .map(|s| (s.line, s.kind, s.name))
            .collect()
    }

    fn has(outline: &[(usize, String, String)], line: usize, kind: &str, name: &str) -> bool {
        outline
            .iter()
            .any(|(l, k, n)| *l == line && k == kind && n == name)
    }

    /// A TypeScript module's outline holds what a reader looks for: its
    /// own bindings by what they hold, its namespaces and ambient modules,
    /// an enum's members, a type's object members, a class's `#private`
    /// members, and a test file's suites and tests — and not a function's
    /// locals.
    #[test]
    fn a_typescript_modules_bindings_namespaces_members_and_tests() {
        let src = "/** The API's base. */\nexport const API_URL = 'https://x';\nlet cache = new Map();\nexport const Card = memo(function Card() { return null });\nconst Button = styled.button`color: red;`;\nexport default function () {}\nnamespace Api { export function get() {} }\ndeclare module \"vue\" { interface X {} }\nenum Color { Red, Green = 2 }\ntype Props = { title: string; onClose(): void };\nclass Store { #items = []; #add() {} count = 0; inc = () => {} }\ndescribe('cart', () => {\n  it('adds', () => {});\n  test.each([1])('adds %i', () => {});\n  it.skip('skips', () => {});\n});\ntest.describe('login', () => { test('works', async () => {}); });\nDeno.test('parses', () => {});\nfunction helper() { const local = 1; }\n";
        let o = outline(src, "typescript");
        for (line, kind, name) in [
            (2, "constant", "API_URL"),
            (3, "variable", "cache"),
            (4, "function", "Card"),
            (5, "constant", "Button"),
            (6, "function", "default"),
            (7, "module", "Api"),
            (7, "function", "get"),
            (8, "module", "vue"),
            (9, "variant", "Red"),
            (9, "variant", "Green"),
            (10, "property", "title"),
            (11, "field", "#items"),
            (11, "method", "#add"),
            (11, "field", "count"),
            (11, "method", "inc"),
            (12, "suite", "cart"),
            (13, "test", "adds"),
            (14, "test", "adds %i"),
            (15, "test", "skips"),
            (17, "suite", "login"),
            (17, "test", "works"),
            (18, "test", "parses"),
            (19, "function", "helper"),
        ] {
            assert!(
                has(&o, line, kind, name),
                "no {kind} {name} on line {line} in {o:?}"
            );
        }
        assert!(
            !o.iter().any(|(_, _, n)| n == "local"),
            "a function's local: {o:?}"
        );
        assert_eq!(
            o.iter().filter(|(_, _, n)| n == "Card").count(),
            1,
            "a binding once, whatever matched it: {o:?}"
        );
        let suite = super::extract(src, "typescript")
            .into_iter()
            .find(|s| s.name == "cart")
            .unwrap();
        assert_eq!(
            (suite.line, suite.end_line),
            (12, 16),
            "a suite spans its tests"
        );
    }

    #[test]
    fn a_javascript_modules_bindings_fields_and_default_export() {
        let o = outline(
            "export const routes = [];\nclass A { count = 0; #secret = 1; onClick = () => {}; #hide() {} }\nexport default () => {};\nconst Comp = forwardRef((props, ref) => null);\n",
            "javascript",
        );
        for (line, kind, name) in [
            (1, "constant", "routes"),
            (2, "field", "count"),
            (2, "field", "#secret"),
            (2, "method", "onClick"),
            (2, "method", "#hide"),
            (3, "function", "default"),
            (4, "function", "Comp"),
        ] {
            assert!(
                has(&o, line, kind, name),
                "no {kind} {name} on line {line} in {o:?}"
            );
        }
    }

    /// A JavaScript function is one entry, however it is named: a binding's
    /// statement and its part of it were listed as two, and a function with
    /// a name of its own was there again under that. It ticked nothing to
    /// tick one of them.
    #[test]
    fn a_javascript_function_is_listed_once_however_it_is_named() {
        let listed = |src: &str, key: &str| -> Vec<String> {
            outline(src, key)
                .iter()
                .map(|(line, kind, name)| format!("{line} {kind} {name}"))
                .collect()
        };
        for (src, wanted) in [
            ("const add = () => 1", &["1 function add"][..]),
            ("const add = () => 1;\n", &["1 function add"]),
            (
                "const add = () => {\n  return 1;\n};\n",
                &["1 function add"],
            ),
            ("export const add = () => 1;\n", &["1 function add"]),
            ("const add = function () {};\n", &["1 function add"]),
            ("const add = async () => 1;\n", &["1 function add"]),
            ("var add = () => 1;\n", &["1 function add"]),
            ("let add = () => 1;\n", &["1 function add"]),
            (
                "function f() {\n  const add = () => 1;\n}\n",
                &["1 function f", "2 function add"],
            ),
            // With a name of its own.
            ("const add = function add() {};\n", &["1 function add"]),
            ("const add = function sum() {};\n", &["1 function add"]),
            ("const add = function* add() {};\n", &["1 function add"]),
            ("exports.add = function add() {};\n", &["1 function add"]),
            (
                "const o = { add: function add() {} };\n",
                &["1 constant o", "1 function add"],
            ),
            (
                "class A { add = function add() {} }\n",
                &["1 class A", "1 method add"],
            ),
            ("const A = class B {};\n", &["1 class A"]),
            (
                "const Row = memo(function Row() {});\n",
                &["1 function Row"],
            ),
            // The module's own name says nothing of it.
            (
                "module.exports = function Cache() {};\n",
                &["1 function Cache"],
            ),
            (
                "module.exports = function () {};\n",
                &["1 function exports"],
            ),
            (
                "var Cache = module.exports = function Cache() {};\n",
                &["1 function Cache"],
            ),
            (
                "const parse = exports.parse = function () {};\n",
                &["1 function parse"],
            ),
            // Two functions are two.
            (
                "add(function add() {});\nconst add = () => 1;\n",
                &["1 function add", "2 function add"],
            ),
            (
                "const a = 1, add = () => 1;\n",
                &["1 constant a", "1 function add"],
            ),
            // Each of a statement's on its own line.
            (
                "var a = require('a'),\n    add = function () {},\n    b = 2;\n",
                &["1 variable a", "2 function add", "3 variable b"],
            ),
        ] {
            assert_eq!(listed(src, "javascript"), wanted, "{src}");
        }
        for src in [
            "const add = (): number => 1;\n",
            "export const add = function add(): number { return 1; };\n",
            "const add = exports.add = () => 1;\n",
        ] {
            assert_eq!(listed(src, "typescript"), ["1 function add"], "{src}");
        }
        for (key, src) in [
            ("vue", "<script setup>\nconst add = () => 1;\n</script>\n"),
            ("svelte", "<script>\n  const add = () => 1;\n</script>\n"),
        ] {
            assert_eq!(listed(src, key), ["2 function add"], "{src}");
        }
    }

    /// The docs show what the whole statement declares, as far as its body:
    /// through a wrapper and a second name too.
    #[test]
    fn a_javascript_bindings_signature_ends_at_its_body() {
        for (src, wanted) in [
            (
                "const add = (a, b) => {\n  return a + b;\n};\n",
                "const add = (a, b) =>",
            ),
            (
                "export const add = function add(a) { return a; };\n",
                "export const add = function add(a)",
            ),
            (
                "const Row = memo(function Row(props) { return null; });\n",
                "const Row = memo(function Row(props)",
            ),
            (
                "var Cache = module.exports = function Cache() { this.a = 1; };\n",
                "var Cache = module.exports = function Cache()",
            ),
            (
                "var a = 1,\n    add = function (x) { return x; };\n",
                "add = function (x)",
            ),
        ] {
            let found = super::extract_located(src, "javascript");
            let add = found
                .iter()
                .find(|l| l.symbol.kind == "function")
                .unwrap_or_else(|| panic!("no function in {src}"));
            let signature = &src[add.declaration.0..add.signature_end];
            assert_eq!(signature.trim(), wanted);
        }
    }

    /// A stylesheet's outline: its rules by their selectors, nested in the
    /// at-rules that hold them, its keyframes and custom properties; SCSS's
    /// mixins, functions and variables, Less's mixins and variables.
    #[test]
    fn a_stylesheets_rules_at_rules_and_variables() {
        let o = outline(
            ":root {\n  --brand: #333;\n}\n.card > h2,\n.card   h3 { color: red; }\n@media (max-width: 600px) {\n  .card { padding: 0; }\n}\n@keyframes spin { from { opacity: 0 } }\n@layer base {\n  a { color: blue }\n}\n",
            "css",
        );
        for (line, kind, name) in [
            (1, "rule", ":root"),
            (2, "variable", "--brand"),
            (4, "rule", ".card > h2, .card h3"),
            (6, "module", "@media (max-width: 600px)"),
            (7, "rule", ".card"),
            (9, "module", "@keyframes spin"),
            (10, "module", "@layer base"),
            (11, "rule", "a"),
        ] {
            assert!(
                has(&o, line, kind, name),
                "no {kind} {name} on line {line} in {o:?}"
            );
        }
        let o = outline(
            "$gap: 4px;\n@mixin pad($n) { padding: $n; }\n@function double($n) { @return $n * 2; }\n.card { &__title { color: red; } }\n",
            "scss",
        );
        for (line, kind, name) in [
            (1, "variable", "$gap"),
            (2, "macro", "pad"),
            (3, "function", "double"),
            (4, "rule", ".card"),
            (4, "rule", "&__title"),
        ] {
            assert!(
                has(&o, line, kind, name),
                "no {kind} {name} on line {line} in {o:?}"
            );
        }
        let o = outline(
            "@gap: 4px;\n.bordered() { border: 1px; }\n.card { .bordered(); }\n",
            "less",
        );
        for (line, kind, name) in [
            (1, "variable", "@gap"),
            (2, "macro", "bordered"),
            (3, "rule", ".card"),
        ] {
            assert!(
                has(&o, line, kind, name),
                "no {kind} {name} on line {line} in {o:?}"
            );
        }
    }

    /// A heading is called by all its words, whatever is among them, and its
    /// level is read off its tag.
    #[test]
    fn a_pages_heading_is_all_its_words() {
        let page = "<h1>The <em>best</em> cart</h1>\n\
                    <h2><a href=\"#x\">A linked title</a></h2>\n\
                    <h2 class=\"a\">\n  On its\n  own lines\n</h2>\n\
                    <h3>Plain &amp; simple &#8212; caf&#xe9; &unknown; R&D</h3>\n\
                    <h2><span>2.1. </span>Numbered<a class=\"headerlink\" href=\"#n\">&#61633;</a></h2>\n\
                    <H4 id=\"big\">Capital<br>letters</H4>\n\
                    <h2><img src=\"a.png\" alt=\"Our &quot;logo&quot;\"></h2>\n\
                    <h2><!-- none --></h2>\n\
                    <h6>Zed</h6><h1>Abe</h1>\n\
                    <header>No heading</header>\n";
        let lines: Vec<&str> = page.lines().collect();
        let listed: Vec<(usize, String, Option<usize>)> = outline(page, "html")
            .into_iter()
            .filter(|(_, kind, _)| kind == "section")
            .map(|(line, _, name)| {
                let level = super::heading_level(lines[line - 1], &name);
                (line, name, level)
            })
            .collect();
        let expected = [
            (1, "The best cart", 1),
            (2, "A linked title", 2),
            (3, "On its own lines", 2),
            (7, "Plain & simple — café &unknown; R&D", 3),
            (8, "2.1. Numbered", 2),
            (9, "Capital letters", 4),
            (10, "Our \"logo\"", 2),
            (12, "Zed", 6),
            (12, "Abe", 1),
        ];
        let expected = expected.map(|(line, name, level)| (line, name.to_string(), Some(level)));
        assert_eq!(listed, expected);
    }

    /// Several keys on one line are listed as they are written; those of a
    /// key on its own line are not: it says them all.
    #[test]
    fn keys_on_one_line_are_in_their_order() {
        let names = |text: &str, lang: &str| -> Vec<String> {
            outline(text, lang)
                .into_iter()
                .map(|(_, _, name)| name)
                .collect()
        };
        let json = "{\"z\": 1, \"a\": {\"m\": 1, \"c\": 2},\n \"b\": {\n  \"y\": 1, \"d\": {\"x\": 1}\n }}\n";
        assert_eq!(names(json, "json"), ["z", "a", "b", "y", "d"]);
        assert_eq!(names(json, "yaml"), ["z", "a", "b", "y", "d"]);
        assert_eq!(
            names("z = 1\n[t]\nb = { c = 1 }\n", "toml"),
            ["z", "t", "b"]
        );
    }

    /// Code that shares a line is listed as it is written: a type before what
    /// is in it.
    #[test]
    fn what_shares_a_line_is_in_the_order_it_is_written() {
        for (lang, text, written) in [
            (
                "typescript",
                "interface Zone { b: number; a: number }\n",
                &["Zone", "b", "a"][..],
            ),
            (
                "rust",
                "enum M {\n    Open { pane: usize, at: usize },\n}\n",
                &["M", "Open", "pane", "at"],
            ),
            (
                "css",
                ".b { --x: 1px; } .a { --w: 2px; }\n",
                &[".b", "--x", ".a", "--w"],
            ),
        ] {
            let listed = outline(text, lang);
            let listed: Vec<&str> = listed.iter().map(|(_, _, name)| name.as_str()).collect();
            assert_eq!(listed, written, "{lang}");
        }
    }

    #[test]
    fn a_pages_headings_and_ids_and_a_json_files_keys() {
        let o = outline(
            "<html><body>\n<h1>Pricing   plans</h1>\n<section id=\"faq\"><h2>FAQ</h2></section>\n<div id=app></div>\n</body></html>\n",
            "html",
        );
        for (line, kind, name) in [
            (2, "section", "Pricing plans"),
            (3, "field", "#faq"),
            (3, "section", "FAQ"),
            (4, "field", "#app"),
        ] {
            assert!(
                has(&o, line, kind, name),
                "no {kind} {name} on line {line} in {o:?}"
            );
        }
        let o = outline(
            "{\n  \"name\": \"web\",\n  \"scripts\": {\n    \"build\": \"vite build\"\n  },\n  \"deep\": { \"a\": { \"b\": 1 } }\n}\n",
            "json",
        );
        for (line, name) in [(2, "name"), (3, "scripts"), (4, "build"), (6, "deep")] {
            assert!(
                has(&o, line, "field", name),
                "no {name} on line {line} in {o:?}"
            );
        }
        assert!(!o.iter().any(|(_, _, n)| n == "b"), "two levels: {o:?}");
    }

    /// A YAML file's keys, two levels of them, each over its own lines, in
    /// each of its documents; of a list, its items that are named.
    #[test]
    fn a_yaml_files_keys() {
        let listed = |src: &str| -> Vec<(usize, usize, String)> {
            super::extract(src, "yaml")
                .into_iter()
                .inspect(|s| assert_eq!(s.kind, "field"))
                .map(|s| (s.line, s.end_line, s.name))
                .collect()
        };
        let is = |found: Vec<(usize, usize, String)>, wanted: &[(usize, usize, &str)]| {
            let found: Vec<(usize, usize, &str)> =
                found.iter().map(|(a, b, n)| (*a, *b, n.as_str())).collect();
            assert_eq!(found, wanted);
        };
        is(
            listed(
                "# A workflow.\nname: CI\n\"on\":\n  push:\n    branches: [main]\n  'pull request':\n\nenv: { A: 1 }\n<<: *shared\njobs:\n  # The build.\n  build:\n    steps:\n      - run: |\n          name: no\n\n  test: {}\n\n\n",
            ),
            &[
                (2, 2, "name"),
                (3, 6, "on"),
                (4, 5, "push"),
                (6, 6, "pull request"),
                (8, 8, "env"),
                (10, 17, "jobs"),
                (12, 15, "build"),
                (17, 17, "test"),
            ],
        );
        is(
            listed("kind: Service\n---\nkind: Deployment\nspec:\n  replicas: 1\n"),
            &[
                (1, 1, "kind"),
                (3, 3, "kind"),
                (4, 5, "spec"),
                (5, 5, "replicas"),
            ],
        );
        is(
            listed("- name: Install\n  hosts: all\n- hosts: web\n- name: \"Set up\"\n"),
            &[(1, 2, "Install"), (4, 4, "Set up")],
        );
        is(listed("just words\n"), &[]);
        is(listed(""), &[]);
    }

    /// A file written to be filled in — a Helm chart's, one with Jinja in
    /// it — has the keys it is written with, each on its line.
    #[test]
    fn a_yaml_templates_keys_are_where_they_are_written() {
        let listed = |src: &str| -> Vec<String> {
            super::extract(src, "yaml")
                .into_iter()
                .map(|s| format!("{}-{} {}", s.line, s.end_line, s.name))
                .collect()
        };
        assert_eq!(
            listed(
                "{{- if .Values.on }}\nkind: Deployment\nmetadata:\n  name: {{ include \"web.name\" . }}\n  labels:\n    {{- include \"web.labels\" . | nindent 4 }}\nspec:\n  {{- if not .Values.scaled }}\n  replicas: {{ .Values.many }}\n  {{- end }}\n  {{ .Values.key }}: 1\n{{- end }}\n",
            ),
            [
                "2-2 kind",
                "3-6 metadata",
                "4-4 name",
                "5-6 labels",
                "7-11 spec",
                "9-9 replicas",
                "11-11 {{ .Values.key }}",
            ]
        );
        assert_eq!(
            listed(
                "{% set v = 1 %}\npackage:\n  name: é {{ v }}\n{# why #}\nbuild:\n  {% if win %}\n  number: 0\n  {% endif %}\n",
            ),
            ["2-3 package", "3-3 name", "5-8 build", "7-7 number"]
        );
        // Lines of a text are the text's, whatever they hold.
        assert_eq!(
            listed(
                "light:\n  is_on: >\n    {% if on %}\n      yes\n    {% endif %}\n    or no\n  next: 1\n",
            ),
            ["1-7 light", "2-6 is_on", "7-7 next"]
        );
        // What a workflow fills in is text to YAML.
        assert_eq!(
            listed("jobs:\n  build:\n    runs-on: ${{ matrix.os }}\n"),
            ["1-3 jobs", "2-3 build"]
        );
    }

    /// One word half typed, and the grammar gives the whole file up: the rest
    /// of it is listed still.
    #[test]
    fn a_half_written_yaml_file_keeps_its_keys() {
        for typed in ["ab", "ab: [", "ab: \"x", "- ab", "[ab", "ab: {{ .x"] {
            let source = format!("name: CI\njobs:\n  build:\n    a: 1\n{typed}\nlast: 1\n");
            let listed: Vec<String> = super::extract(&source, "yaml")
                .into_iter()
                .filter(|s| s.name != "ab")
                .map(|s| format!("{}-{} {}", s.line, s.end_line, s.name))
                .collect();
            let jobs = if typed == "- ab" {
                "2-5 jobs"
            } else {
                "2-4 jobs"
            };
            assert_eq!(
                listed,
                ["1-1 name", jobs, "3-4 build", "6-6 last"],
                "{typed}"
            );
        }
    }

    /// A TOML file's tables by their heads, each with its keys, and the keys
    /// over the first: a table ends with its last key, not at the next one's
    /// head.
    #[test]
    fn a_toml_files_tables_and_keys() {
        let listed = |src: &str| -> Vec<String> {
            super::extract(src, "toml")
                .into_iter()
                .inspect(|s| assert_eq!(s.kind, "field"))
                .map(|s| format!("{}-{} {}", s.line, s.end_line, s.name))
                .collect()
        };
        assert_eq!(
            listed(
                "# Ours.\ntitle = \"x\"\nowner.name = \"Tom\"\n\n[package]\nname = \"clew\" # it\n\"a key\" = [\n  1,\n]\n\n# More.\n[dependencies.tokio]\nversion = { a = 1 }\n\n# One.\n[[bin]]\npath = \"a\"\n[[bin]]\n[tool.\"my tool\"]\n",
            ),
            [
                "2-2 title",
                "3-3 owner.name",
                "5-9 package",
                "6-6 name",
                "7-9 a key",
                "12-13 dependencies.tokio",
                "13-13 version",
                "16-17 bin",
                "18-18 bin",
                "19-19 tool.\"my tool\"",
            ]
        );
        // A list's items, each one row, by the names they give.
        assert_eq!(
            listed(
                "[[package]]\nname = \"serde\" # it\nversion = \"1\"\n\n[[package]]\nversion = \"2\"\n'name' = 'a b'\n[[package]]\nname = 1\n",
            ),
            ["1-3 package serde", "5-7 package a b", "8-9 package"]
        );
        // Half written, all but the line that is.
        assert_eq!(
            listed("[package]\nname = \"clew\nversion = \"1\"\n[dependencies]\nserde = \n"),
            ["1-3 package", "3-3 version", "4-5 dependencies"]
        );
    }

    /// A component file's outline is its script's, each symbol on the line
    /// the file has it.
    #[test]
    fn a_component_files_outline_is_its_scripts() {
        let o = outline(
            "<template>\n  <p>{{ n }}</p>\n</template>\n<script setup lang=\"ts\">\nconst n = ref(0)\nfunction inc() { n.value++ }\n</script>\n<style>p { color: red }</style>\n",
            "vue",
        );
        assert_eq!(
            o,
            [
                (5, "constant".into(), "n".into()),
                (6, "function".into(), "inc".into())
            ]
        );
        let o = outline(
            "<script>\n  export let name = 'x';\n  function greet() {}\n</script>\n<h1>{name}</h1>\n",
            "svelte",
        );
        assert_eq!(
            o,
            [
                (2, "variable".into(), "name".into()),
                (3, "function".into(), "greet".into())
            ]
        );
        let o = outline(
            "---\nconst title = 'Hi'\nfunction slug(s: string) { return s }\n---\n<h1>{title}</h1>\n",
            "astro",
        );
        assert_eq!(
            o,
            [
                (2, "constant".into(), "title".into()),
                (3, "function".into(), "slug".into())
            ]
        );
        let (lang, view) = crate::highlight::read_as(
            "vue",
            "<template><a/></template>\n<script>\nlet x = 1\n</script>\n",
        )
        .unwrap();
        assert_eq!(lang, crate::highlight::Lang::JavaScript);
        assert_eq!(
            view.lines().nth(2),
            Some("let x = 1"),
            "every line where the file has it"
        );
        assert_eq!(
            view.len(),
            "<template><a/></template>\n<script>\nlet x = 1\n</script>\n".len()
        );
        assert!(
            crate::highlight::read_as("vue", "<template><a/></template>\n")
                .is_some_and(|(l, _)| l == crate::highlight::Lang::Vue),
            "no script: the component as it is"
        );
    }
}
