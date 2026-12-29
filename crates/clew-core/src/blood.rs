//! Blood (<https://blood-lang.org>): what Clew reads of a `.blood` file
//! that its grammar does not say by itself.
//!
//! A file belongs to a package and declares the namespaces its items are in
//! (`namespace shop.cart`, to the next one or the file's end). There are no
//! imports: another namespace's item is written by its path (`shop.cart.total`).
//! A type's methods are written apart from it, named through it
//! (`fn Line.total(l: Line)`); a function named through a path is put in
//! that namespace, whatever the file's own (`fn kv.internal.open` in
//! `namespace kv`); and a test is a block named by a string
//! (`test "shapes" { … }`).

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use crate::imports::RawImport;
use crate::outline::Located;
use crate::projectcalls::CallSite;

/// The ground the grammar's own highlight query is laid over: a name that
/// nothing else says more of is a variable. First, so that every later
/// pattern wins over it.
pub const HIGHLIGHTS_GROUND: &str = r#"
(identifier) @variable
"#;

/// What Clew's styles call the parts the grammar's own query names in
/// another editor's words, or leaves to the node around them: laid after
/// that query, so each of these wins, and among them a later one over an
/// earlier. A name is first what its letters say — a type's begins with a
/// capital, a constant's is all capitals — then what stands around it
/// says more: what a declaration names, what a call calls, a variant
/// after its type's name.
pub const HIGHLIGHTS: &str = r#"
(boolean) @constant.builtin
(self) @variable.builtin

; What a path reaches after its first name: `l.qty`.
(path (path_segment) (path_segment (identifier) @property))

((identifier) @type (#match? @type "^[A-Z]"))
((identifier) @constant (#match? @constant "^[A-Z][A-Z0-9_]+$"))

(type_segment [(identifier) (raw_identifier)] @type)
(type_path (type_segment (identifier) @module) . ".")
(type_parameter name: [(identifier) (raw_identifier)] @type)
(type_arguments ["<" ">"] @punctuation.bracket)
(type_parameters ["<" ">"] @punctuation.bracket)
(scalar_type) @type.builtin
(self_type) @type.builtin

(namespace_item [(identifier) (raw_identifier)] @module)
(const_item [(identifier) (raw_identifier)] @constant . ":")

; What a type's or a constant's name begins with, where a path names it
; (`struct std.rand.Rng`, `const std.u64.MAX`): the namespace it is put in.
([
  (struct_item (identifier) @module . ".")
  (enum_item (identifier) @module . ".")
  (trait_item (identifier) @module . ".")
  (type_item (identifier) @module . ".")
  (service_item (identifier) @module . ".")
  (layer_item (identifier) @module . ".")
  (bundle_item (identifier) @module . ".")
  (const_item (identifier) @module . ".")
 ]
 (#match? @module "^[a-z_]"))

; A function is named last: what stands before the dot is the type it is
; a method of (`fn Line.total`), or the namespace it is put in
; (`fn kv.internal.open`).
(fn_item name: [(identifier) (raw_identifier)] @type . ".")
((fn_item (identifier) @module . ".")
  (#match? @module "^[a-z_]"))
(fn_item
  name: [(identifier) (raw_identifier)] @function.definition
  . [(parameters) (type_parameters)])
(fn_item
  "." . name: [(identifier) (raw_identifier)] @function.definition
  . [(parameters) (type_parameters)])

(call_expr
  function: (primary (path (path_segment (identifier) @function) .)))
(call_expr
  function: (member_expr property: (identifier) @function.method))
(generic_call_expr
  function: (primary (path (path_segment (identifier) @function) .)))
(generic_call_expr
  function: (member_expr property: (identifier) @function.method))

(parameter name: [(identifier) (raw_identifier)] @variable.parameter)
(closure_parameter name: [(identifier) (raw_identifier)] @variable.parameter)
(block_params name: [(identifier) (raw_identifier)] @variable.parameter)

; What builds an enum's value is no call: `.Some(x)`, `Shape.Pt(3, 4)`,
; `Status.Open`.
(variant name: [(identifier) (raw_identifier)] @constructor)
(implicit_variant [(identifier) (raw_identifier)] @constructor)
((call_expr
  function: (member_expr property: (identifier) @constructor))
  (#match? @constructor "^[A-Z]"))
((member_expr
  object: (primary (path (path_segment (identifier) @type) .))
  property: (identifier) @constructor)
  (#match? @type "^[A-Z]")
  (#match? @constructor "^[A-Z]"))
((path
  (path_segment (identifier) @type)
  . (path_segment (identifier) @constructor) .)
  (#match? @type "^[A-Z]")
  (#match? @constructor "^[A-Z]"))

(attribute) @attribute
(attribute [(identifier) (raw_identifier)] @attribute)
(pin) @attribute

(interpolation_name) @embedded
(doc_comment) @comment
"#;

/// The outline: namespaces, types (structs, enums and their variants,
/// traits, type aliases, services, layers and bundles), what gives a type
/// a trait (`impl Priced for Line`, named so: [`impl_name`]), constants,
/// functions — one named through a type (`fn Line.total`) that type's
/// method ([`member_of`]), as a trait's, an `impl`'s, a service's and a
/// layer's are theirs (each first, so it is a method before it is a
/// function), one named through a namespace alone (`fn kv.internal.open`)
/// a function of it — and tests, named by their titles ([`test_title`]:
/// the pattern names the title in its quotes). A type or a
/// constant named through a path (`struct std.rand.Rng`) is named here by
/// the path's first word, the one a pattern can reach: the outline takes
/// its last ([`last_name`]).
pub const TAGS: &str = r#"
(namespace_item . [(identifier) (raw_identifier)] @name) @definition.module
(struct_item name: [(identifier) (raw_identifier)] @name) @definition.struct
(enum_item name: [(identifier) (raw_identifier)] @name) @definition.enum
(variant name: [(identifier) (raw_identifier)] @name) @definition.variant
(trait_item name: [(identifier) (raw_identifier)] @name) @definition.trait
(impl_item trait: (type_path) @name) @definition.impl
(type_item name: [(identifier) (raw_identifier)] @name) @definition.type
(service_item name: [(identifier) (raw_identifier)] @name) @definition.interface
(layer_item name: [(identifier) (raw_identifier)] @name) @definition.class
(bundle_item name: [(identifier) (raw_identifier)] @name) @definition.type
(const_item name: [(identifier) (raw_identifier)] @name . [":" "."]) @definition.constant
(trait_item (fn_item name: [(identifier) (raw_identifier)] @name . [(parameters) (type_parameters)]) @definition.method)
(impl_item (fn_item name: [(identifier) (raw_identifier)] @name . [(parameters) (type_parameters)]) @definition.method)
(service_item (fn_item name: [(identifier) (raw_identifier)] @name . [(parameters) (type_parameters)]) @definition.method)
(layer_item (fn_item name: [(identifier) (raw_identifier)] @name . [(parameters) (type_parameters)]) @definition.method)
((fn_item (identifier) @_of . "." . name: [(identifier) (raw_identifier)] @name . [(parameters) (type_parameters)]) @definition.method
  (#match? @_of "^[A-Z]"))
(fn_item "." . name: [(identifier) (raw_identifier)] @name . [(parameters) (type_parameters)]) @definition.function
(fn_item name: [(identifier) (raw_identifier)] @name . [(parameters) (type_parameters)]) @definition.function
(test_item name: (string) @name) @definition.test
"#;

/// The text of `node`.
fn text<'a>(node: Node, src: &'a str) -> &'a str {
    src.get(node.byte_range()).unwrap_or("")
}

/// The names a declaration is named by, in order: one for `fn area`, the
/// type and then the function for `fn Line.total`.
fn names<'a>(def: Node<'a>) -> Vec<Node<'a>> {
    let mut cursor = def.walk();
    def.children_by_field_name("name", &mut cursor)
        .filter(|n| n.is_named())
        .collect()
}

/// The declarations a path may name: `fn kv.internal.open`,
/// `struct std.rand.Rng`, `const std.u64.MAX`.
const PLACED: &[&str] = &[
    "fn_item",
    "struct_item",
    "enum_item",
    "trait_item",
    "type_item",
    "service_item",
    "layer_item",
    "bundle_item",
    "const_item",
];

/// The last word a declaration is named by, and where it begins: `Rng` of
/// `struct std.rand.Rng`, the name it is known by. `None` for what no path
/// names (a namespace, an `impl`, a test).
pub fn last_name<'a>(def: Node, src: &'a str) -> Option<(&'a str, usize)> {
    if !PLACED.contains(&def.kind()) {
        return None;
    }
    let name = names(def).pop()?;
    Some((text(name, src), name.start_byte()))
}

/// What a declaration's name says before its last word: the namespace it
/// is put in, where its path begins as one does (`kv.internal` for
/// `fn kv.internal.open`, `std.rand` for `struct std.rand.Rng`, whatever
/// namespace the file is in), and the type it belongs to (`Line` for
/// `fn Line.total`; both for `fn std.rand.Rng.next`). Neither for one
/// named by one word.
fn placed(def: Node, src: &str) -> (Option<String>, Option<String>) {
    if !PLACED.contains(&def.kind()) {
        return (None, None);
    }
    let names: Vec<&str> = names(def)
        .into_iter()
        .map(|name| said(text(name, src)))
        .collect();
    let Some((_, before)) = names.split_last() else {
        return (None, None);
    };
    let lead = before.iter().take_while(|part| !capital(part)).count();
    (
        (lead > 0).then(|| before[..lead].join(".")),
        before[lead..].last().map(|ty| ty.to_string()),
    )
}

/// The type a declaration belongs to, written apart from it: `Line` for
/// `fn Line.total(l: Line)`, `RunError` for `enum RunError.Kind`. One named
/// by one word is nobody's, and one named through a namespace
/// (`fn kv.internal.open`) that namespace's.
pub fn member_of(def: Node, src: &str) -> Option<String> {
    placed(def, src).1
}

/// A test's title as Blood reads its quoted name: its escapes for what
/// they stand for (`\"`, `\\`, `\n`), `$$` for a dollar, and `$name` or
/// `${…}` as written — a title holds no values. `quoted` begins at the
/// opening quote. What `blood test -k` is given, and the outline's name.
pub fn test_title(quoted: &str) -> Option<String> {
    let mut chars = quoted.trim_start().strip_prefix('"')?.chars().peekable();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                '0' => out.push('\0'),
                // (`\u{1F600}`.)
                'u' if chars.peek() == Some(&'{') => {
                    let code: String = chars.by_ref().skip(1).take_while(|c| *c != '}').collect();
                    out.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
                }
                other => out.push(other),
            },
            '$' if chars.peek() == Some(&'$') => {
                chars.next();
                out.push('$');
            }
            c => out.push(c),
        }
    }
    None
}

/// A declaration without the attributes before it: `pub fn a()` of
/// `@inline(always) @overflow(wrap) pub fn a()`, on one line or several.
pub(crate) fn past_attributes(decl: &str) -> &str {
    let mut rest = decl.trim_start();
    while let Some(after) = rest.strip_prefix('@') {
        // (Its name, a path's too: `@std.Json(tag: "type")`.)
        let word = after
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.')))
            .unwrap_or(after.len());
        let mut after = &after[word..];
        if after.starts_with('(') {
            // (To the bracket that closes it, past what is quoted.)
            let (mut depth, mut quoted, mut escaped, mut end) = (0usize, false, false, None);
            for (at, c) in after.char_indices() {
                match c {
                    _ if escaped => escaped = false,
                    '\\' if quoted => escaped = true,
                    '"' => quoted = !quoted,
                    '(' if !quoted => depth += 1,
                    ')' if !quoted => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(at + 1);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let Some(end) = end else {
                return rest;
            };
            after = &after[end..];
        }
        rest = after.trim_start();
    }
    rest
}

/// The words before a declaration's own: `pub`, `priv`, and what says how
/// it is held.
const MODIFIERS: &[&str] = &["pub", "priv", "extern", "linear", "shareable"];

/// The words that declare what a path may name ([`PLACED`]).
const NAMED_BY: &[&str] = &[
    "fn", "struct", "enum", "trait", "type", "const", "service", "layer", "bundle",
];

/// A declaration's name as its line writes it, where that is more than one
/// word: `Line.total` on the line `pub fn Line.total(l: Line) -> u64 {`,
/// `std.rand.Rng` on `@inline pub struct std.rand.Rng {`. What the outline
/// lists it by: nothing over it there says whose it is.
pub fn written_name(line: &str) -> Option<&str> {
    let mut rest = past_attributes(line);
    loop {
        let word = rest
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .next()
            .unwrap_or("");
        let after = rest[word.len()..].trim_start();
        if NAMED_BY.contains(&word) {
            rest = after;
            break;
        }
        if word.is_empty() || !MODIFIERS.contains(&word) {
            return None;
        }
        rest = after;
    }
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '#')))
        .unwrap_or(rest.len());
    let name = &rest[..end];
    (name.contains('.') && !name.starts_with('.') && !name.ends_with('.')).then_some(name)
}

/// The words an item is declared by: where its modifiers end.
const ITEM_WORDS: &[&str] = &[
    "fn",
    "struct",
    "enum",
    "trait",
    "impl",
    "type",
    "const",
    "service",
    "layer",
    "bundle",
    "test",
    "prop",
    "namespace",
    "linear",
    "shareable",
    "extern",
];

/// Whether the declaration that begins `decl` is its package's to give:
/// everything is, but what is declared `priv` (`pub` says so in words; a
/// declaration with neither is public for now, the language's guide says).
pub fn is_public(decl: &str) -> bool {
    let decl = past_attributes(decl);
    for word in decl.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
        if word == "priv" {
            return false;
        }
        if ITEM_WORDS.contains(&word) {
            break;
        }
    }
    true
}

/// Separates a namespace's path from the type a function belongs to, in
/// [`crate::projectcalls::FileContext::namespaces`]: `shop.cart#Line` for
/// `fn Line.total` in `namespace shop.cart`, `shop.cart` for a function of
/// the namespace itself.
pub const MEMBER: char = '#';

/// After a function's place, the namespace its file is in where it is
/// written, where that is another than the one its name puts it in:
/// `shop.rounding@shop` for `fn shop.rounding.even` under
/// `namespace shop;`. A name alone in its body is that namespace's first,
/// and its own's after ([`within`]) — so Blood's own checker reads it.
pub const WITHIN: char = '@';

/// A place as [`Context::places`] gives it, in its parts: the namespace,
/// the type where it is one's, and the namespace it is written in
/// ([`WITHIN`]; its own, as a rule).
pub fn within(place: &str) -> (&str, Option<&str>, &str) {
    let (place, written_in) = match place.split_once(WITHIN) {
        Some((place, written_in)) => (place, Some(written_in)),
        None => (place, None),
    };
    let (space, of) = match place.split_once(MEMBER) {
        Some((space, of)) => (space, Some(of)),
        None => (place, None),
    };
    (space, of, written_in.unwrap_or(space))
}

/// The declarations that call: a function, and a test (a `prop` too).
const FN_KINDS: &[&str] = &["fn_item", "test_item"];

/// A name as it is said: a raw one (`r#type`) without its mark.
fn said(name: &str) -> &str {
    name.strip_prefix("r#").unwrap_or(name)
}

/// Whether `name` begins as a type's or a variant's does (`Line`, `Some`),
/// which no function's or namespace's does.
fn capital(name: &str) -> bool {
    said(name).chars().next().is_some_and(char::is_uppercase)
}

/// The types the language has built in: `u64.MAX` is one's own constant,
/// through no namespace.
const SCALARS: &[&str] = &[
    "bool", "str", "u8", "u16", "u32", "u64", "i8", "i16", "i32", "i64", "f16", "f32", "f64",
];

/// Whether `name` may be a namespace's: all in small letters (`std`,
/// `kv`, `io_uring`). One with a capital in it is a type's, a variant's
/// or a constant's, however it begins (`Line`, `MAX`, `incr_L0`).
fn spaced(name: &str) -> bool {
    !name.chars().any(char::is_uppercase)
}

/// Whether `name` is written as a constant is: `MAX`, `TEST_LOOPBACK`.
fn shouted(name: &str) -> bool {
    name.len() > 1
        && name
            .chars()
            .all(|c| c.is_uppercase() || c.is_ascii_digit() || c == '_')
        && name.chars().any(char::is_uppercase)
}

/// The names of a hidden path's parts, each its own child (`shop.cart` of
/// a `namespace`, a function's `Line.total`): the plain names among
/// `nodes`, joined.
fn dotted<'a>(nodes: impl Iterator<Item = Node<'a>>, src: &str) -> String {
    nodes
        .filter(|n| matches!(n.kind(), "identifier" | "raw_identifier"))
        .map(|n| said(text(n, src)))
        .collect::<Vec<_>>()
        .join(".")
}

/// A namespace by its whole path, as the outline names it: `shop.cart`
/// for `namespace shop.cart`.
pub fn namespace_name(def: Node, src: &str) -> String {
    let mut cursor = def.walk();
    dotted(def.named_children(&mut cursor), src)
}

/// A type as a heading names it: its last name, its arguments kept
/// (`Stack<T>` for `shop.Stack<T>`).
fn short_type(ty: Node, src: &str) -> String {
    let said = text(ty, src);
    let said: String = said.split_whitespace().collect::<Vec<_>>().join(" ");
    // (The path before its last name, where no argument's own path is.)
    let head = said.split('<').next().unwrap_or(&said);
    match head.rfind('.') {
        Some(dot) => said[dot + 1..].to_string(),
        None => said,
    }
}

/// What an `impl` gives, as the outline names it: `Priced for Line` for
/// `impl Priced for Line`.
pub fn impl_name(def: Node, src: &str) -> Option<String> {
    let of = |field: &str| def.child_by_field_name(field).map(|ty| short_type(ty, src));
    Some(format!("{} for {}", of("trait")?, of("type")?))
}

/// The trait an `impl` gives and the type it gives it to, by their names
/// alone, from the outline's name for it ([`impl_name`]): `Priced` and
/// `Line` for `Priced for Line`, `Show` and `Stack` for `Show for Stack<T>`.
pub fn implemented(name: &str) -> Option<(&str, &str)> {
    let (given, to) = name.split_once(" for ")?;
    fn bare(ty: &str) -> Option<&str> {
        let ty = ty.split('<').next()?.trim();
        (!ty.is_empty() && ty.chars().all(|c| c.is_alphanumeric() || c == '_')).then_some(ty)
    }
    Some((bare(given)?, bare(to)?))
}

/// Whether a node of `kind` owns the definitions directly inside it: a
/// type and its fields or variants, a trait, an `impl`, a service or a
/// layer and its functions.
pub fn holds(kind: &str) -> bool {
    matches!(
        kind,
        "struct_item" | "enum_item" | "trait_item" | "impl_item" | "service_item" | "layer_item"
    )
}

/// The ways through a function that `weakspots` does not count by the
/// names its grammar shares with others (a `match`'s arms are counted
/// there): each `if`, loop and `match`, each failure a `catch` takes, each
/// `&&` and `||` — and how deep the first three nest, an `else if` on its
/// `if`'s level.
pub fn decisions(function: Node) -> (usize, usize) {
    fn walk(node: Node, depth: usize, out: &mut (usize, usize)) {
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            let mut inner = depth;
            match child.kind() {
                "if_expr" | "for_expr" | "while_expr" | "loop_expr" | "match_expr" => {
                    out.0 += 1;
                    // (The grammar gives an `else if` no name under
                    // its `if`: it is the `if` there that is neither the
                    // condition nor what is done.)
                    let chained = child.kind() == "if_expr"
                        && node.kind() == "if_expr"
                        && ["condition", "then"].iter().all(|part| {
                            node.child_by_field_name(part)
                                .is_none_or(|part| part.id() != child.id())
                        });
                    if !chained {
                        inner = depth + 1;
                        out.1 = out.1.max(inner);
                    }
                }
                "catch_arm" => out.0 += 1,
                "binary_expr" => {
                    let mut signs = child.walk();
                    if child
                        .children(&mut signs)
                        .any(|c| matches!(c.kind(), "&&" | "||"))
                    {
                        out.0 += 1;
                    }
                }
                _ => {}
            }
            walk(child, inner, out);
        }
    }
    let mut out = (0, 0);
    walk(function, 0, &mut out);
    out
}

/// The 1-based line a declaration's own words begin on: past the
/// attributes it holds (`@derive(Copy)` on the line above `pub struct`).
pub fn declared_line(def: Node) -> usize {
    let mut cursor = def.walk();
    def.children(&mut cursor)
        .find(|c| !matches!(c.kind(), "attribute" | "pin"))
        .map_or(def.start_position().row, |c| c.start_position().row)
        + 1
}

/// The namespaces of a file, each with the byte it begins at: one runs to
/// the next, or to the file's end.
fn namespaces(root: Node, src: &str) -> Vec<(usize, String)> {
    let mut cursor = root.walk();
    root.named_children(&mut cursor)
        .filter(|n| n.kind() == "namespace_item")
        .map(|n| (n.start_byte(), namespace_name(n, src)))
        .collect()
}

/// The namespace the byte `at` is in, `""` before a file's first.
fn namespace_at(spaces: &[(usize, String)], at: usize) -> &str {
    spaces
        .iter()
        .rev()
        .find(|(from, _)| *from <= at)
        .map_or("", |(_, path)| path.as_str())
}

/// A type as its declaration names it, its arguments and what it is seen
/// through dropped: `shop.cart.Line` for `view shop.cart.Line<T>`. `None`
/// for one with no name of its own (a slice, a tuple, a function's).
fn type_name(ty: Node, src: &str) -> Option<String> {
    match ty.kind() {
        "self_type" => Some("Self".to_string()),
        "type_path" => {
            let mut cursor = ty.walk();
            let parts: Vec<&str> = ty
                .named_children(&mut cursor)
                .filter(|c| c.kind() == "type_segment")
                .filter_map(|segment| segment.named_child(0))
                .map(|name| said(text(name, src)))
                .collect();
            (!parts.is_empty()).then(|| parts.join("."))
        }
        "view_type" | "dyn_type" => {
            let mut cursor = ty.walk();
            ty.named_children(&mut cursor)
                .find_map(|inner| type_name(inner, src))
        }
        _ => None,
    }
}

/// The last name of a dotted one: `Line` of `shop.cart.Line`.
fn last(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// The type a function belongs to: the one it is named through
/// ([`member_of`]), the one an `impl` is for, or the trait, service or
/// layer it is declared in.
fn holder_of(def: Node, src: &str) -> Option<String> {
    if let Some(of) = member_of(def, src) {
        return Some(of);
    }
    let parent = def.parent()?;
    match parent.kind() {
        "impl_item" => parent
            .child_by_field_name("type")
            .and_then(|ty| type_name(ty, src))
            .map(|ty| last(&ty).to_string()),
        "trait_item" | "service_item" | "layer_item" => names(parent)
            .last()
            .map(|name| said(text(*name, src)).to_string()),
        _ => None,
    }
}

/// What a definition at `node` (any node inside its declaration) belongs
/// to: a function's type ([`holder_of`]), a variant's enum, a field's
/// struct.
pub fn owner_of(node: Node, src: &str) -> Option<String> {
    let mut cur = Some(node);
    while let Some(n) = cur {
        match n.kind() {
            "fn_item" => return holder_of(n, src),
            "enum_item" | "struct_item" if n.id() != node.id() => {
                return names(n)
                    .last()
                    .map(|name| said(text(*name, src)).to_string());
            }
            _ => {}
        }
        cur = n.parent();
    }
    None
}

/// The name a declaration that calls goes by in the outline: a function's
/// last name, a test's title.
fn declared_name(def: Node, src: &str) -> Option<String> {
    match def.kind() {
        "fn_item" => names(def)
            .last()
            .map(|name| said(text(*name, src)).to_string()),
        "test_item" => test_title(text(def.child_by_field_name("name")?, src)),
        _ => None,
    }
}

/// What a file says for the graph, beyond its calls.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Context {
    /// Each function's and test's namespace, the type it belongs to
    /// where it has one ([`MEMBER`]), and the namespace it is written in
    /// where that is another ([`WITHIN`]), by its definition line. Each
    /// type's own too, by its declaration's: what says a namespace has
    /// the type, where the type has no function written for it.
    pub places: Vec<(usize, String)>,
    /// Each type an `impl` is for, with the trait it implements: a value
    /// of the type has the trait's own functions too.
    pub types: Vec<(String, Vec<String>)>,
}

/// A place ([`Context::places`]): the namespace a name puts its
/// declaration in (`written`), else the one it is written in; the type it
/// is, or belongs to.
fn place(written: Option<&str>, of: Option<&str>, written_in: &str) -> String {
    let space = written.unwrap_or(written_in);
    let mut place = match of {
        Some(of) => format!("{space}{MEMBER}{of}"),
        None => space.to_string(),
    };
    if space != written_in {
        place.push(WITHIN);
        place.push_str(written_in);
    }
    place
}

/// Read what `src` says for the graph ([`Context`]).
pub fn context(src: &str) -> Context {
    let Some(tree) = crate::highlight::parse(src, crate::highlight::Lang::Blood) else {
        return Context::default();
    };
    let root = tree.root_node();
    let spaces = namespaces(root, src);
    let mut out = Context::default();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "fn_item" | "test_item" => {
                // (The namespace its own name puts it in, or the name of
                // the trait, service or layer it is declared in; in an
                // `impl`, the one the type is written in: a type's
                // functions are where the type is.)
                let written = placed(node, src).0.or_else(|| {
                    let holder = node.parent()?;
                    match holder.kind() {
                        "impl_item" => {
                            let ty = type_name(holder.child_by_field_name("type")?, src)?;
                            ty.rsplit_once('.').map(|(space, _)| space.to_string())
                        }
                        _ => placed(holder, src).0,
                    }
                });
                let written_in = namespace_at(&spaces, node.start_byte());
                let of = holder_of(node, src);
                out.places.push((
                    declared_line(node),
                    place(written.as_deref(), of.as_deref(), written_in),
                ));
                continue;
            }
            kind if PLACED.contains(&kind) && kind != "const_item" => {
                if let Some((name, _)) = last_name(node, src) {
                    out.places.push((
                        declared_line(node),
                        place(
                            placed(node, src).0.as_deref(),
                            Some(said(name)),
                            namespace_at(&spaces, node.start_byte()),
                        ),
                    ));
                }
            }
            "impl_item" => {
                let of = |field: &str| {
                    node.child_by_field_name(field)
                        .and_then(|ty| type_name(ty, src))
                        .map(|ty| last(&ty).to_string())
                };
                if let (Some(ty), Some(tr)) = (of("type"), of("trait")) {
                    out.types.push((ty, vec![tr]));
                }
            }
            _ => {}
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    out.places.sort();
    out
}

/// The names of a path written as an expression, in order: `shop`, `tax`,
/// `rate` for `shop.tax.rate`; `self`, `qty` for `self.qty`. `None` for
/// what is no plain path (a call's result, an index).
fn chain<'a>(node: Node, src: &'a str) -> Option<Vec<&'a str>> {
    match node.kind() {
        "primary" | "applied_head" => chain(node.named_child(0)?, src),
        "self" => Some(vec!["self"]),
        "self_type" => Some(vec!["Self"]),
        "identifier" | "raw_identifier" => Some(vec![said(text(node, src))]),
        "path" => {
            let mut cursor = node.walk();
            let parts: Vec<&str> = node
                .named_children(&mut cursor)
                .filter(|c| c.kind() == "path_segment")
                .map(|c| said(text(c, src)))
                .collect();
            (!parts.is_empty()).then_some(parts)
        }
        "member_expr" | "applied_member_expr" => {
            let property = node.child_by_field_name("property")?;
            if !matches!(property.kind(), "identifier" | "raw_identifier") {
                return None;
            }
            let mut on = chain(node.child_by_field_name("object")?, src)?;
            on.push(said(text(property, src)));
            Some(on)
        }
        _ => None,
    }
}

/// Whether `node` is a call: `f(x)`, `f<T>(x)`.
fn is_call(node: Node) -> bool {
    matches!(node.kind(), "call_expr" | "generic_call_expr")
}

/// What is called with the block `block` as its one argument, written
/// with no brackets: `build` of `let doc = build { b => … }`, `v.each` of
/// `v.each { x => … }`. The grammar reads such a call as the name and,
/// after it, a block of its own — one that takes parameters, which no
/// block standing alone does: the name the statement before ends in, on
/// the block's line.
fn called_with_block<'a>(block: Node<'a>) -> Option<Node<'a>> {
    if block.kind() != "block" {
        return None;
    }
    let mut cursor = block.walk();
    if !block
        .named_children(&mut cursor)
        .any(|c| c.kind() == "block_params")
    {
        return None;
    }
    let statement = block.parent().filter(|p| p.kind() == "statement")?;
    let mut before = statement.prev_named_sibling()?;
    while before.kind().contains("comment") {
        before = before.prev_named_sibling()?;
    }
    // (The last thing the statement says, a few levels down: a `let`'s
    // value, what is given to a name, the right of a sum.)
    let mut node = before;
    for _ in 0..8 {
        let called = match node.kind() {
            "member_expr" | "applied_member_expr" => true,
            "primary" => node.named_child(0).is_some_and(|c| c.kind() == "path"),
            _ => false,
        };
        if called {
            return (node.end_position().row == block.start_position().row).then_some(node);
        }
        let mut cursor = node.walk();
        let last = node.named_children(&mut cursor).last()?;
        if last.end_byte() != node.end_byte() {
            return None;
        }
        node = last;
    }
    None
}

/// The type a value is built as, where its expression says: `Line` for
/// `Line.new("a")`, `Line.from_row(r)?`, `Line.open(p)`, `Line { … }` —
/// the type's own constructors by their names, as the language's guide
/// gives them.
fn built(value: Node, src: &str) -> Option<String> {
    let mut value = value;
    loop {
        value = match value.kind() {
            "question_expr" | "try_result_expr" => value.named_child(0)?,
            // (A block after the call: its own, or the next line's that
            // the grammar reads as its own.)
            "call_block_expr" => match value.child_by_field_name("function") {
                Some(function) if function.kind() != "primary" => function,
                _ => break,
            },
            _ => break,
        };
    }
    let mut path = match value.kind() {
        "construct_expr" => chain(value.named_child(0)?, src)?,
        _ if is_call(value) => {
            let mut path = chain(value.child_by_field_name("function")?, src)?;
            let made = *path.last()?;
            if matches!(made, "new" | "open" | "default") || made.starts_with("from_") {
                path.pop();
            } else if !capital(made) {
                return None;
            }
            path
        }
        _ => return None,
    };
    // An enum's value is the enum's, built by its variant's name after
    // the enum's own: `Door.Open { since: 3 }`, `Shape.Pt(3, 4)`.
    if let [.., of, variant] = path[..]
        && capital(of)
        && capital(variant)
        && !shouted(of)
    {
        path.pop();
    }
    path.last()
        .is_some_and(|ty| capital(ty) && !shouted(ty))
        .then(|| path.join("."))
}

/// What a function's own code says of the names in it.
#[derive(Debug, Default)]
struct Scope {
    /// The names it binds, each with the byte the name is a value from:
    /// a parameter, a pattern's name (`for l in`, `.Some(v) =>`), a
    /// `let`'s — that one after the line its `let` begins on, whose own
    /// value cannot name it (`let total = total(n)` calls the function
    /// `total`). The line, not the statement: the grammar reads a block
    /// on the next line as the value's own (`let c = make()` and then
    /// `{ … }`), and the statement would run on through it.
    bound: HashMap<String, usize>,
    /// Every other name that stands alone somewhere in it, with the first
    /// byte it does: a value bound in a way not followed here
    /// (`if x is .Some(v)`), or a function handed on by its name — which
    /// a namespace never is.
    read: HashMap<String, usize>,
    /// The type each value is declared or built as.
    types: HashMap<String, String>,
    /// The function's own type parameters: a value of one is of no type
    /// known here.
    generic: HashSet<String>,
    /// The type the function belongs to ([`holder_of`]).
    holder: Option<String>,
}

impl Scope {
    /// `name` is bound from the byte `from` on.
    fn bind(&mut self, name: &str, from: usize) {
        let first = self.bound.entry(name.to_string()).or_insert(from);
        *first = (*first).min(from);
    }

    /// Whether `name` is a value at the byte `at`, not a namespace's or a
    /// type's first name.
    fn is_value(&self, name: &str, at: usize) -> bool {
        // (A name the function binds is one from there, or from where it
        // first stands alone, bound otherwise before; one it never binds,
        // wherever it stands alone.)
        match self.bound.get(name) {
            Some(from) => *from <= at || self.read.get(name).is_some_and(|read| *read <= at),
            None => self.read.contains_key(name),
        }
    }

    /// Whether `name` is one the function has bound at the byte `at`:
    /// calling it calls what it holds, not a function of the name.
    fn is_bound(&self, name: &str, at: usize) -> bool {
        self.bound.get(name).is_some_and(|from| *from <= at)
    }

    fn of(decl: Node, src: &str) -> Scope {
        let mut out = Scope {
            holder: holder_of(decl, src),
            ..Scope::default()
        };
        // What a service or a layer keeps (`let hits = 0`) is a value in
        // each of its functions, as what a layer is made with is
        // (`layer Fixed(ns: u64): Clock`).
        // (Each node with the byte its names are bound from, where it is
        // part of a pattern: a `let`'s, a loop's, a `match` arm's.)
        let mut stack: Vec<(Node, Option<usize>)> = vec![(decl, None)];
        if let Some(parent) = decl.parent() {
            let mut cursor = parent.walk();
            for member in parent.named_children(&mut cursor) {
                match member.kind() {
                    "let_member" => {
                        if let Some(name) = member.child_by_field_name("name") {
                            out.bind(said(text(name, src)), 0);
                        }
                    }
                    "parameters" => stack.push((member, None)),
                    _ => {}
                }
            }
        }
        while let Some((node, bound_from)) = stack.pop() {
            match node.kind() {
                "parameter" | "closure_parameter" | "loop_state" => {
                    if let Some(name) = node.child_by_field_name("name") {
                        let name = said(text(name, src)).to_string();
                        if let Some(ty) = node
                            .child_by_field_name("type")
                            .and_then(|ty| type_name(ty, src))
                        {
                            out.types.insert(name.clone(), ty);
                        }
                        // (A function's own from its first byte: a
                        // layer's are written before it or after.)
                        let from = match node.kind() {
                            "parameter" => 0,
                            _ => node.start_byte(),
                        };
                        out.bind(&name, from);
                    }
                }
                "block_params" => {
                    let mut cursor = node.walk();
                    for name in node.children_by_field_name("name", &mut cursor) {
                        out.bind(said(text(name, src)), node.start_byte());
                    }
                }
                // A field by its name alone is a local of the name: bound
                // by a pattern (`.Paid { at } =>`), or read to build a
                // value (`Line { sku, qty: 1 }`).
                "field_initializer" if node.child_by_field_name("value").is_none() => {
                    if let Some(name) = node.child_by_field_name("name") {
                        out.stands_alone(said(text(name, src)), node, bound_from);
                    }
                }
                "type_parameter" => {
                    if let Some(name) = node.child_by_field_name("name") {
                        out.generic.insert(said(text(name, src)).to_string());
                    }
                }
                "let_statement" => {
                    let name = node
                        .child_by_field_name("pattern")
                        .and_then(|pattern| chain(pattern, src))
                        .filter(|path| path.len() == 1)
                        .map(|path| path[0].to_string());
                    let ty = node
                        .child_by_field_name("type")
                        .and_then(|ty| type_name(ty, src))
                        .or_else(|| {
                            node.child_by_field_name("value")
                                .and_then(|value| built(value, src))
                        });
                    if let (Some(name), Some(ty)) = (name, ty) {
                        out.types.insert(name, ty);
                    }
                }
                // A name alone: not what a call calls, nor what a longer
                // path begins with (`shop` of `shop.tax.rate(n)`).
                "path" if node.named_child_count() == 1 => {
                    let alone = node.parent().is_none_or(|primary| {
                        primary.kind() != "primary"
                            || primary.parent().is_none_or(|around| {
                                let is = |field: &str| {
                                    around
                                        .child_by_field_name(field)
                                        .is_some_and(|f| f.id() == primary.id())
                                };
                                match around.kind() {
                                    "member_expr" | "applied_member_expr" => !is("object"),
                                    _ if is_call(around) => !is("function"),
                                    _ => true,
                                }
                            })
                    });
                    let name = said(text(node, src));
                    if alone && !capital(name) {
                        out.stands_alone(name, node, bound_from);
                    }
                }
                _ => {}
            }
            // What `node` binds by a pattern holds from the end of a
            // `let`'s first line, and from where any other begins: a list
            // built over a loop names its item first
            // (`[l.total() for l in ls]`).
            let mut binds = None;
            let mut cursor = node.walk();
            if cursor.goto_first_child() {
                loop {
                    let child = cursor.node();
                    if child.is_named() {
                        let from = match cursor.field_name() {
                            Some("pattern") => Some(*binds.get_or_insert_with(|| {
                                match node.kind() {
                                    "let_statement" => src[node.start_byte()..]
                                        .find('\n')
                                        .map_or(src.len(), |end| node.start_byte() + end)
                                        .min(node.end_byte()),
                                    _ => node.start_byte(),
                                }
                            })),
                            _ => bound_from,
                        };
                        stack.push((child, from));
                    }
                    if !cursor.goto_next_sibling() {
                        break;
                    }
                }
            }
        }
        out
    }

    /// `name` stands alone at `node`: bound from the byte `bound_from`,
    /// where it is part of a pattern, else read.
    fn stands_alone(&mut self, name: &str, node: Node, bound_from: Option<usize>) {
        match bound_from {
            Some(from) => self.bind(name, from),
            None => {
                let first = self
                    .read
                    .entry(name.to_string())
                    .or_insert(node.start_byte());
                *first = (*first).min(node.start_byte());
            }
        }
    }

    /// What a path's first name is at the byte `at`, for what is reached
    /// through it.
    fn through(&self, path: &[&str], at: usize) -> Through {
        let Some((first, rest)) = path.split_first() else {
            return Through::Value;
        };
        match *first {
            // (`self.total()`, `Self.new()`: the function's own type's;
            // `self.lines.len()` is a field's, of no type known here.)
            "self" | "Self" => match (&self.holder, rest.is_empty()) {
                (Some(holder), true) => Through::Path(holder.clone()),
                (Some(holder), false) if *first == "Self" => {
                    Through::Path(format!("{holder}.{}", rest.join(".")))
                }
                _ => Through::Value,
            },
            name if self.is_value(name, at) => match (self.types.get(name), rest.is_empty()) {
                (Some(ty), true) if ty == "Self" => match &self.holder {
                    Some(holder) => Through::Path(holder.clone()),
                    None => Through::Value,
                },
                (Some(ty), true) if !self.generic.contains(ty) => Through::Path(ty.clone()),
                _ => Through::Value,
            },
            // A constant's value, however it is written (`MAX`,
            // `incr_L0`).
            name if !capital(name) && !spaced(name) => Through::Value,
            name if shouted(name) => Through::Value,
            _ => Through::Path(path.join(".")),
        }
    }
}

/// What a call is made through ([`Scope::through`]).
enum Through {
    /// A namespace, a type, or both (`shop.cart`, `Line`, `shop.cart.Line`):
    /// for a value of a known type, that type.
    Path(String),
    /// A value of no type known here.
    Value,
}

/// The call sites of a Blood file, each attributed to the function or the
/// test of the outline around it. A call through a path is said with the
/// path as its qualifier: a namespace's function (`shop.tax.rate(n)`), a
/// type's (`Line.new("a")`), or a value's whose type the code says
/// (`l.total()` with `l: Line` is `Line`'s). What builds an enum's value
/// (`.Some(x)`, `Shape.Pt(3, 4)`) is no call.
pub fn calls(root: Node, src: &str, symbols: &[Located]) -> Vec<CallSite> {
    let callable: HashSet<&str> = symbols
        .iter()
        .filter(|l| crate::projectcalls::is_node_kind(&l.symbol.kind))
        .map(|l| l.symbol.name.as_str())
        .collect();
    let mut out = Vec::new();
    // (The node, and the callable around it by its name and declaration.)
    let mut stack: Vec<(Node, Option<(String, usize)>)> = vec![(root, None)];
    let mut decls: HashMap<usize, Node> = HashMap::new();
    let mut scopes: HashMap<usize, Scope> = HashMap::new();
    let nowhere = Scope::default();
    while let Some((node, enclosing)) = stack.pop() {
        let own = FN_KINDS
            .contains(&node.kind())
            .then(|| declared_name(node, src))
            .flatten()
            .filter(|name| callable.contains(name.as_str()))
            .map(|name| {
                decls.insert(node.id(), node);
                (name, node.id())
            });
        let current = own.or(enclosing);
        let called = match is_call(node) {
            true => node.child_by_field_name("function"),
            false => called_with_block(node),
        };
        if let Some(function) = called {
            let scope = match current.as_ref().and_then(|(_, id)| decls.get(id)) {
                Some(decl) => scopes
                    .entry(decl.id())
                    .or_insert_with(|| Scope::of(*decl, src)),
                None => &nowhere,
            };
            let site = |callee: &str, method: bool, qualifier: Option<String>| CallSite {
                caller: current.as_ref().map(|(name, _)| name.clone()),
                callee: callee.to_string(),
                method,
                receiver: None,
                qualifier,
                arity: None,
                arguments: None,
                more_lists: 0,
                constant: None,
                line: function.start_position().row + 1,
            };
            match chain(function, src) {
                Some(path) => match path.split_last() {
                    // (A value called — a parameter, a local holding a
                    // function — is what was passed. A name the function
                    // only hands on is a function's: `twice(n, total) +
                    // total(n)`.)
                    Some((name, [])) => {
                        let value = scope.is_bound(name, function.start_byte()) || *name == "self";
                        if !capital(name) && !value {
                            out.push(site(name, false, None));
                        }
                    }
                    Some((name, before)) if !capital(name) => {
                        match scope.through(before, function.start_byte()) {
                            Through::Path(path) => out.push(site(name, true, Some(path))),
                            Through::Value => out.push(site(name, true, None)),
                        }
                    }
                    _ => {}
                },
                // Called on what is no plain path: a call's result, an
                // index, a literal.
                None => {
                    if matches!(function.kind(), "member_expr" | "applied_member_expr")
                        && let Some(property) = function
                            .child_by_field_name("property")
                            .filter(|p| matches!(p.kind(), "identifier" | "raw_identifier"))
                    {
                        let name = said(text(property, src));
                        if !capital(name) {
                            out.push(site(name, true, None));
                        }
                    }
                }
            }
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            stack.push((child, current.clone()));
        }
    }
    out.sort_by_key(|site| site.line);
    out
}

/// Where a call through `path`, made in the namespace `own`, looks: the
/// namespace whose function it is where the whole path names one of
/// `spaces`, else the type it ends in and the namespace written before
/// that — the caller's own where none is written.
pub fn reached<'a>(
    path: &'a str,
    own: &'a str,
    spaces: &HashSet<&str>,
) -> (Option<&'a str>, Option<&'a str>) {
    if spaces.contains(path) {
        return (Some(path), None);
    }
    match path.rsplit_once('.') {
        Some((before, ty)) => (Some(before), Some(ty)),
        None => (Some(own), Some(path)),
    }
}

/// The import query: a file's namespaces. What it names of others' is
/// read off its paths ([`imports`]).
pub const IMPORT_QUERY: &str = "(namespace_item) @namespace";

/// What a file says it is part of and what it names of others': each
/// `namespace` it declares (a declaration, as a C# file's is) or puts
/// something in by its name (`fn kv.internal.open`,
/// `struct std.rand.Rng`), and each
/// path it reaches something through that begins as a namespace does —
/// `shop.tax.rate` for `shop.tax.rate(n)`, `http` for `http.Client` —
/// once, at its first line. Whichever beginning of the path is a
/// namespace the project declares is the one named: the graph knows, not
/// this file.
pub fn imports(root: Node, src: &str) -> Vec<RawImport> {
    let mut out: Vec<RawImport> = namespaces(root, src)
        .into_iter()
        .map(|(at, path)| RawImport {
            module: path,
            line: src[..at].matches('\n').count() + 1,
            is_mod_decl: true,
        })
        .collect();
    let mut named: HashMap<String, usize> = HashMap::new();
    let mut scopes: HashMap<usize, Scope> = HashMap::new();
    let nowhere = Scope::default();
    // Where the grammar could not read the code (a form newer than it),
    // what it makes of the lines around is no reading to go by: a local's
    // `let` lost, a later function's lines under an earlier one's name, a
    // value's fields read as a `needs` list. Only what is in a declaration
    // read whole — itself, and each declaration it is in — is taken; of
    // what is in none (a struct's fields), what is in an item read whole
    // — an item, not lines left over at the file's own level, which in
    // such a file are a function's that lost its heading.
    let broken = root.has_error();
    let mut stack: Vec<(Node, Option<Node>, bool, bool)> = vec![(root, None, true, true)];
    while let Some((node, enclosing, around, item)) = stack.pop() {
        // (A constant's value may be a block with locals of its own:
        // `const LUT: [u64; 64] = { for n in 0..64 { … n.leading_zeros() … } }`.)
        let declares = matches!(node.kind(), "fn_item" | "test_item" | "const_item");
        let current = match declares {
            true => Some(node),
            false => enclosing,
        };
        // `around`: each declaration this is in was read whole; `item`:
        // the item of the file's own level it is in was.
        let around = match declares {
            true => around && !node.has_error(),
            false => around,
        };
        let read = match current {
            Some(_) => around,
            None => item,
        };
        // What is put in a namespace by its name is that namespace's
        // here, as what is under a `namespace` line is.
        if let Some(space) = placed(node, src).0 {
            let line = declared_line(node);
            match out.iter_mut().find(|said| said.module == space) {
                // (At the first of them: they are met in no order.)
                Some(said) => said.line = said.line.min(line),
                None => out.push(RawImport {
                    module: space,
                    line,
                    is_mod_decl: true,
                }),
            }
        }
        let line = node.start_position().row + 1;
        let mut note = |path: &[&str]| {
            // The path as far as it can be a namespace's: its names before
            // the first a type's, a constant's or a variant's.
            let lead: Vec<&str> = path
                .iter()
                .copied()
                .take_while(|part| spaced(part))
                .collect();
            // (`assert` is the language's word: a `let assert .Some(m) = …`
            // is read as a path through it.)
            if lead.is_empty()
                || (lead.len() == path.len() && lead.len() < 2)
                || lead[0] == "assert"
            {
                return;
            }
            let first = named.entry(lead.join(".")).or_insert(line);
            *first = (*first).min(line);
        };
        match node.kind() {
            "type_path" if read => {
                if let Some(ty) = type_name(node, src) {
                    let parts: Vec<&str> = ty.split('.').collect();
                    if parts.len() > 1 {
                        note(&parts);
                    }
                }
            }
            // `needs { std.sys.Stdio, http.Client }`: each path its own
            // run of names.
            "brace_list" if read => {
                let mut cursor = node.walk();
                let mut path: Vec<&str> = Vec::new();
                let mut joined = false;
                for child in node.children(&mut cursor) {
                    match child.kind() {
                        "identifier" | "raw_identifier" => {
                            if !joined && !path.is_empty() {
                                if path.len() > 1 {
                                    note(&path);
                                }
                                path.clear();
                            }
                            path.push(said(text(child, src)));
                            joined = false;
                        }
                        "." => joined = true,
                        _ => {}
                    }
                }
                if path.len() > 1 {
                    note(&path);
                }
            }
            "path" | "member_expr" | "applied_member_expr" => {
                if let Some(path) = chain(node, src) {
                    let scope = match current {
                        Some(decl) => scopes
                            .entry(decl.id())
                            .or_insert_with(|| Scope::of(decl, src)),
                        None => &nowhere,
                    };
                    let value = matches!(path[0], "self" | "Self")
                        || scope.is_value(path[0], node.start_byte())
                        || shouted(path[0])
                        || SCALARS.contains(&path[0]);
                    if path.len() > 1 && !value && read {
                        note(&path);
                    }
                    // (Its parts are the same path, shorter.)
                    continue;
                }
            }
            _ => {}
        }
        // (Under a holder of declarations — an `impl`, a layer — one of
        // them that is not read leaves the others as they are.)
        let of_file = node.id() == root.id();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            let item = match of_file {
                true => !child.has_error() && (!broken || child.kind().ends_with("_item")),
                false => item,
            };
            stack.push((child, current, around, item));
        }
    }
    out.sort_by(|a, b| (a.line, &a.module).cmp(&(b.line, &b.module)));
    let mut named: Vec<(String, usize)> = named.into_iter().collect();
    named.sort_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
    out.extend(named.into_iter().map(|(path, line)| RawImport {
        module: path,
        line,
        is_mod_decl: false,
    }));
    out
}

/// What the Imports tree says for one of a file's [`imports`]: the
/// namespace it declares, or the path it names, as written.
pub fn statement(raw: &RawImport) -> String {
    match raw.is_mod_decl {
        true => format!("namespace {}", raw.module),
        false => raw.module.clone(),
    }
}

#[cfg(test)]
mod tests {
    use crate::highlight::{Lang, parse};

    const SAMPLE: &str = include_str!("../tests/fixtures/langs/a.blood");

    /// The outline of a Blood file: its namespaces by their paths, its
    /// types and their variants, an `impl` by what it gives to what, each
    /// function — a method where it is a trait's, an `impl`'s, a
    /// service's, or named through a type, which it is then of — and its
    /// tests by their titles. Each is at the line its own words begin on,
    /// past its attributes; a signature alone has no body.
    #[test]
    fn the_outline_names_what_a_blood_file_declares() {
        let located = crate::outline::extract_located(SAMPLE, "blood");
        let got: Vec<(usize, &str, &str)> = located
            .iter()
            .map(|l| {
                (
                    l.symbol.line,
                    l.symbol.kind.as_str(),
                    l.symbol.name.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (2, "module", "shop.cart"),
                (5, "constant", "MAX_LINES"),
                (9, "struct", "Line"),
                (16, "enum", "Status"),
                (17, "variant", "Open"),
                (18, "variant", "Paid"),
                (22, "trait", "Priced"),
                (24, "method", "price"),
                (27, "impl", "Priced for Line"),
                (28, "method", "price"),
                (32, "method", "new"),
                (35, "method", "total"),
                (38, "function", "sum"),
                (50, "interface", "Store"),
                (51, "method", "save"),
                (54, "function", "first"),
                (56, "function", "main"),
                (62, "test", "a line costs its quantity"),
                (67, "module", "shop.tax"),
                (70, "function", "of"),
            ]
        );
        let of = |line: usize| located.iter().find(|l| l.symbol.line == line).unwrap();
        assert_eq!(of(9).decl_line, 8, "its attribute's line");
        assert_eq!(of(32).owner.member_of.as_deref(), Some("Line"));
        assert_eq!(of(35).owner.member_of.as_deref(), Some("Line"));
        assert_eq!(of(38).owner.member_of, None);
        assert_eq!(of(24).body, None, "a signature");
        assert_eq!(of(28).body, Some((28, 28)));
        assert_eq!(of(38).body, Some((38, 47)));
    }

    /// What a file's docs say: the `///` lines above a declaration, past
    /// its attributes, and the ones above its first `namespace` for the
    /// file itself.
    #[test]
    fn a_blood_declarations_doc_is_the_lines_above_it() {
        let symbols = crate::outline::extract(SAMPLE, "blood");
        let docs = crate::docs::extract(SAMPLE, "blood", &symbols);
        let doc = |line: usize| docs.get(&line).map(String::as_str);
        assert_eq!(doc(9), Some("One line of a cart."));
        assert_eq!(doc(35), Some("What a line costs, with its tax."));
        assert_eq!(doc(24), Some("The price, in cents."));
        assert_eq!(doc(54), None);
        assert_eq!(
            crate::apidoc::module_doc(SAMPLE, "blood"),
            "A shop's cart, and what it costs."
        );
        assert_eq!(
            crate::apidoc::module_doc("/// One.\npub fn one() {}\n", "blood"),
            ""
        );
    }

    /// A call says what it is made through: nothing for a bare name, a
    /// namespace's path, a type, or the type a value is declared or built
    /// as. A value of no type known is said to be one; a variant built is
    /// no call.
    #[test]
    fn a_blood_call_says_what_it_is_made_through() {
        let located = crate::outline::extract_located(SAMPLE, "blood");
        let tree = parse(SAMPLE, Lang::Blood).unwrap();
        let got: Vec<(usize, String, String, bool, Option<String>)> =
            super::calls(tree.root_node(), SAMPLE, &located)
                .into_iter()
                .map(|c| {
                    (
                        c.line,
                        c.caller.unwrap_or_default(),
                        c.callee,
                        c.method,
                        c.qualifier,
                    )
                })
                .collect();
        let call =
            |line: usize, caller: &str, callee: &str, method: bool, through: Option<&str>| {
                (
                    line,
                    caller.to_string(),
                    callee.to_string(),
                    method,
                    through.map(str::to_string),
                )
            };
        let title = "a line costs its quantity";
        let want = vec![
            call(35, "total", "price", true, Some("Line")),
            call(35, "total", "of", true, Some("shop.tax")),
            call(35, "total", "price", true, Some("Line")),
            // (`for l in lines`: of no type said.)
            call(41, "sum", "total", true, None),
            call(54, "first", "new", true, Some("Line")),
            call(57, "main", "first", false, None),
            call(58, "main", "eprintln", true, Some("std.sys.Stdio")),
            // (`let l = first()`: what `first` gives is not said here.)
            call(58, "main", "total", true, None),
            call(63, title, "new", true, Some("Line")),
            call(64, title, "total", true, Some("Line")),
        ];
        let sorted = |mut calls: Vec<(usize, String, String, bool, Option<String>)>| {
            calls.sort();
            calls
        };
        assert_eq!(sorted(got), sorted(want));
    }

    /// A file's imports are the namespaces it declares, and the paths it
    /// names something of another's by: each once, at its first line,
    /// never a value's own members.
    #[test]
    fn a_blood_file_names_other_namespaces_by_their_paths() {
        let got: Vec<(usize, String, bool)> = crate::imports::imports_of(SAMPLE, "blood")
            .into_iter()
            .map(|i| (i.line, i.module, i.is_mod_decl))
            .collect();
        assert_eq!(
            got,
            [
                (2, "shop.cart".to_string(), true),
                (67, "shop.tax".to_string(), true),
                (35, "shop.tax.of".to_string(), false),
                (38, "std".to_string(), false),
                (56, "std.sys".to_string(), false),
            ]
        );
        let said = |module: &str, declares: bool| {
            super::statement(&crate::imports::RawImport {
                module: module.to_string(),
                line: 1,
                is_mod_decl: declares,
            })
        };
        assert_eq!(said("shop.cart", true), "namespace shop.cart");
        assert_eq!(said("shop.tax.of", false), "shop.tax.of");
    }

    /// Where each function is, and what its types implement.
    #[test]
    fn a_blood_files_functions_are_placed_by_namespace_and_type() {
        let said = super::context(SAMPLE);
        // (Each type's own place too, by its declaration's line.)
        assert_eq!(
            said.places,
            [
                (9, "shop.cart#Line".to_string()),
                (16, "shop.cart#Status".to_string()),
                (22, "shop.cart#Priced".to_string()),
                (24, "shop.cart#Priced".to_string()),
                (28, "shop.cart#Line".to_string()),
                (32, "shop.cart#Line".to_string()),
                (35, "shop.cart#Line".to_string()),
                (38, "shop.cart".to_string()),
                (50, "shop.cart#Store".to_string()),
                (51, "shop.cart#Store".to_string()),
                (54, "shop.cart".to_string()),
                (56, "shop.cart".to_string()),
                (62, "shop.cart".to_string()),
                (70, "shop.tax".to_string()),
            ]
        );
        assert_eq!(
            said.types,
            [("Line".to_string(), vec!["Priced".to_string()])]
        );
        assert_eq!(
            super::implemented("Priced for Line"),
            Some(("Priced", "Line"))
        );
        assert_eq!(
            super::implemented("Show for Stack<T>"),
            Some(("Show", "Stack"))
        );
        assert_eq!(super::implemented("Line"), None);
        let spaces = std::collections::HashSet::from(["shop.cart", "shop.tax"]);
        assert_eq!(
            super::reached("shop.tax", "shop.cart", &spaces),
            (Some("shop.tax"), None)
        );
        assert_eq!(
            super::reached("Line", "shop.cart", &spaces),
            (Some("shop.cart"), Some("Line"))
        );
        assert_eq!(
            super::reached("shop.tax.Line", "shop.cart", &spaces),
            (Some("shop.tax"), Some("Line"))
        );
    }

    /// A function's ways through are counted: its `if`s (an `else if` on
    /// its `if`'s level), loops and `match`es, what a `catch` takes, its
    /// `&&` and `||`, and how deep they nest.
    #[test]
    fn a_blood_functions_ways_through_are_counted() {
        let src = "namespace a\npub fn f(x: u64, ok: bool) -> u64 {\n    if x > 1 && ok {\n        for i in 0..x {\n            while ok || i > 2 { }\n        }\n    } else if x > 0 {\n        return 1\n    } else {\n        return 2\n    }\n    let n = parse(x) catch { _ => 0 }\n    match n { 0 => 1, _ => 2 }\n}\n";
        let tree = parse(src, Lang::Blood).unwrap();
        assert!(
            !tree.root_node().has_error(),
            "{}",
            tree.root_node().to_sexp()
        );
        // if, &&, for, while, ||, else if, catch's arm, match.
        assert_eq!(super::decisions(tree.root_node()), (8, 3));
    }

    /// A function named through a path is that namespace's, whatever the
    /// file's own: a function of it in the outline, placed there for the
    /// call graph, and the namespace one the file declares. Through a type
    /// too (`fn shop.tax.Rate.of`), it is that type's method there.
    #[test]
    fn a_blood_function_named_by_a_path_is_that_namespaces() {
        let src = "namespace shop\n\npub fn shop.tax.rate(n: u64) -> u64 { n / 10 }\n\npub fn shop.tax.Rate.of(n: u64) -> u64 { shop.tax.rate(n) }\n\npub fn Line.total(n: u64) -> u64 { n }\n\npub fn plain() -> u64 { shop.tax.rate(1) }\n";
        let rows: Vec<(String, String, usize)> = crate::outline::extract(src, "blood")
            .into_iter()
            .map(|s| (s.kind, s.name, s.line))
            .collect();
        let row = |kind: &str, name: &str, line: usize| (kind.to_string(), name.to_string(), line);
        assert_eq!(
            rows,
            [
                row("module", "shop", 1),
                row("function", "rate", 3),
                row("method", "of", 5),
                row("method", "total", 7),
                row("function", "plain", 9),
            ]
        );
        // (Each with the namespace it is written in, where that is
        // another: a name alone in it is that one's first.)
        let said = super::context(src);
        assert_eq!(
            said.places,
            [
                (3, "shop.tax@shop".to_string()),
                (5, "shop.tax#Rate@shop".to_string()),
                (7, "shop#Line".to_string()),
                (9, "shop".to_string()),
            ]
        );
        assert_eq!(
            super::within("shop.tax#Rate@shop"),
            ("shop.tax", Some("Rate"), "shop")
        );
        assert_eq!(super::within("shop#Line"), ("shop", Some("Line"), "shop"));
        assert_eq!(super::within("shop"), ("shop", None, "shop"));
        let tree = parse(src, Lang::Blood).unwrap();
        let named: Vec<(String, usize, bool)> = super::imports(tree.root_node(), src)
            .into_iter()
            .map(|raw| (raw.module, raw.line, raw.is_mod_decl))
            .collect();
        // (What it names of `shop.tax` is its own: the graph draws no
        // arrow from a file to a namespace it declares.)
        assert_eq!(
            named,
            [
                ("shop".to_string(), 1, true),
                ("shop.tax".to_string(), 3, true),
                ("shop.tax.rate".to_string(), 5, false),
            ]
        );
        for (line, name) in [
            ("pub fn Line.total(l: Line) -> u64 {", Some("Line.total")),
            (
                "priv fn kv.internal.open<T>(x: T)",
                Some("kv.internal.open"),
            ),
            ("    fn price(l: Self) -> u64;", None),
            ("pub fn plain() -> u64 {", None),
            ("test \"fn A.b\" {", None),
            ("let f = fn_table.get(1)", None),
            // (Past the attributes on its line.)
            ("@inline pub fn Span.end(move s: Span) {", Some("Span.end")),
            (
                "@inline(always) @overflow(wrap) priv fn std.bigint.swar(w: u64)",
                Some("std.bigint.swar"),
            ),
            (
                "@std.Json(tag: \"a)b\") pub struct std.rand.Rng {",
                Some("std.rand.Rng"),
            ),
            ("@inline pub fn plain() {", None),
            // (A type's and a constant's too.)
            ("pub struct std.Map<K, V> {", Some("std.Map")),
            (
                "priv enum RunError.Kind { Soft, Hard }",
                Some("RunError.Kind"),
            ),
            ("pub const std.u64.MAX: u64 = 1", Some("std.u64.MAX")),
            ("pub layer Greeter.Plain: Greeter {", Some("Greeter.Plain")),
            ("pub struct Line {", None),
        ] {
            assert_eq!(super::written_name(line), name, "{line}");
        }
    }

    /// A type or a constant named through a path is known by the path's
    /// last name, in the namespace the path says or of the type it says —
    /// `struct std.rand.Rng` is `Rng`, not `std` — and the namespace is one
    /// the file declares. Blood's own library is written so throughout.
    #[test]
    fn a_blood_type_named_by_a_path_goes_by_its_last_name() {
        let src = "namespace std;\n\npub struct std.rand.Rng {\n    state: u64,\n}\n\nenum std.rt.ScopeExit { Done, Failed(str) }\n\npriv enum RunError.Kind { Soft, Hard }\n\npub type std.rand.Bound = u64;\n\npub trait std.io.Show {\n    fn show(x: Self) -> str;\n}\n\npub const std.u64.MAX: u64 = 9;\n\npub const PLAIN: u64 = 1;\n\npub struct std.Map<K, V> {\n    keys: [K],\n}\n\npub layer Greeter.Plain: Greeter {\n    fn greet() -> str { \"hi\" }\n}\n\nimpl std.io.Show for std.rand.Rng {\n    fn show(x: std.rand.Rng) -> str { \"rng\" }\n}\n";
        let rows: Vec<(String, String, Option<String>)> =
            crate::outline::extract_located(src, "blood")
                .into_iter()
                .filter(|l| l.symbol.kind != "variant")
                .map(|l| (l.symbol.kind, l.symbol.name, l.owner.member_of))
                .collect();
        let row = |kind: &str, name: &str, of: Option<&str>| {
            (kind.to_string(), name.to_string(), of.map(str::to_string))
        };
        assert_eq!(
            rows,
            [
                row("module", "std", None),
                row("struct", "Rng", None),
                row("enum", "ScopeExit", None),
                row("enum", "Kind", Some("RunError")),
                row("type", "Bound", None),
                row("trait", "Show", None),
                row("method", "show", None),
                row("constant", "MAX", None),
                row("constant", "PLAIN", None),
                row("struct", "Map", None),
                row("class", "Plain", Some("Greeter")),
                row("method", "greet", None),
                row("impl", "Show for Rng", None),
                row("method", "show", None),
            ]
        );
        // The name's own place in the line: where a jump to it lands.
        let rng = crate::outline::extract(src, "blood")
            .into_iter()
            .find(|s| s.name == "Rng")
            .unwrap();
        assert_eq!(rng.line, 3);
        let tree = parse(src, Lang::Blood).unwrap();
        let declared: Vec<String> = super::imports(tree.root_node(), src)
            .into_iter()
            .filter(|raw| raw.is_mod_decl)
            .map(|raw| raw.module)
            .collect();
        assert_eq!(declared, ["std", "std.rand", "std.rt", "std.io", "std.u64"]);
        // A trait's function is where the trait is, an `impl`'s where its
        // type is: each written under `namespace std`.
        let places = super::context(src).places;
        let at = |line: usize| {
            let place = places.iter().find(|(at, _)| *at == line);
            place.map(|(_, place)| place.as_str())
        };
        assert_eq!(at(3), Some("std.rand#Rng@std"));
        assert_eq!(at(14), Some("std.io#Show@std"));
        assert_eq!(at(30), Some("std.rand#Rng@std"));
        assert_eq!(at(26), Some("std#Plain"));
    }

    /// A name is a value from where it is bound: `let total = total(n)`
    /// calls the function, and so does a function that only hands the
    /// name on (`twice(n, total)`). A namespace's name is one until a
    /// local takes it (`let kv = kv.open(p)`). An enum's value is the
    /// enum's by whichever variant builds it.
    #[test]
    fn a_blood_local_named_as_a_function_hides_it_only_after() {
        let src = "namespace t;\n\nfn total(n: u64) -> u64 { n }\n\nfn twice(n: u64, f: fn(u64) -> u64) -> u64 { f(f(n)) }\n\nfn shadow(n: u64) -> u64 {\n    let total = total(n)\n    let d = Door.Open { since: 3 }\n    d.age()\n    let s = Shape.Pt(3, 4)\n    s.area()\n    total(n)\n}\n\nfn hands_on(n: u64) -> u64 {\n    twice(n, total) + total(n)\n}\n\nfn opens(path: str) -> u64 {\n    let kv = kv.open(path)\n    kv.get(\"a\")\n}\n\npriv const LUT: u64 = {\n    let acc = 0\n    for n in 0..4 { acc + n.leading_zeros() }\n    acc\n};\n";
        let located = crate::outline::extract_located(src, "blood");
        let tree = parse(src, Lang::Blood).unwrap();
        assert!(!tree.root_node().has_error(), "the sample is read whole");
        let calls: Vec<(usize, String, Option<String>)> =
            super::calls(tree.root_node(), src, &located)
                .into_iter()
                .filter(|c| c.caller.is_some())
                .map(|c| (c.line, c.callee, c.qualifier))
                .collect();
        let call = |line: usize, callee: &str, through: Option<&str>| {
            (line, callee.to_string(), through.map(str::to_string))
        };
        assert_eq!(
            calls,
            [
                // (`f(f(n))` calls what was passed: no function `f`.)
                call(8, "total", None),
                call(10, "age", Some("Door")),
                call(12, "area", Some("Shape")),
                // (Line 13's `total(n)` calls the local.)
                call(17, "total", None),
                call(17, "twice", None),
                call(21, "open", Some("kv")),
                call(22, "get", None),
            ]
        );
        // (`n` in the constant's block is its loop's, no package.)
        let named: Vec<String> = super::imports(tree.root_node(), src)
            .into_iter()
            .filter(|raw| !raw.is_mod_decl)
            .map(|raw| raw.module)
            .collect();
        assert_eq!(named, ["kv.open"]);

        // A block on the line after a `let` is read by the grammar as its
        // value's own: the name the `let` binds is a value in it all the
        // same. And one bound by an `is` is a value from there, whatever
        // binds the name again further down; a list's item is one before
        // the loop that names it.
        let after = "namespace t;\n\nfn uses(port: u64) -> u64 {\n    let cfg: Config = make()\n    {\n        let _ = core.submit_open(cfg.prepare(port))\n    }\n    if cfg.late is .Some(err) {\n        fail err.clone()\n    }\n    match cfg.other {\n        .Err(err) => 1,\n        _ => 0,\n    }\n    [ep.to_endpoint() for ep in cfg.endpoints]\n}\n";
        let tree = parse(after, Lang::Blood).unwrap();
        assert!(!tree.root_node().has_error(), "the sample is read whole");
        let named: Vec<String> = super::imports(tree.root_node(), after)
            .into_iter()
            .filter(|raw| !raw.is_mod_decl)
            .map(|raw| raw.module)
            .collect();
        assert_eq!(named, ["core.submit_open"]);

        // A name with a capital in it is a constant's, however it begins:
        // no package.
        let consts = "namespace t;\n\nfn title() -> u64 {\n    incr_L0.len() + dm_DEFAULT_TITLE.clone().len() + kv.open(1)\n}\n";
        let tree = parse(consts, Lang::Blood).unwrap();
        assert!(!tree.root_node().has_error(), "the sample is read whole");
        let named: Vec<String> = super::imports(tree.root_node(), consts)
            .into_iter()
            .filter(|raw| !raw.is_mod_decl)
            .map(|raw| raw.module)
            .collect();
        assert_eq!(named, ["kv.open"]);

        // In a file the grammar could not read whole, a declaration it
        // could not is no reading to go by (a local's `let` may be lost
        // with it); one beside it that it could, and a whole item, are.
        let lost = "namespace t;\n\nfn probe(n: u64) -> u64 soon ~~ {\n    let lines = make()\n    lines.push(n)\n    kv.open(n)\n}\n\nstruct Held { c: http.Client }\n\nfn fine() -> u64 { db.open(2) }\n";
        let tree = parse(lost, Lang::Blood).unwrap();
        assert!(tree.root_node().has_error(), "the sample is not read whole");
        let named: Vec<String> = super::imports(tree.root_node(), lost)
            .into_iter()
            .filter(|raw| !raw.is_mod_decl)
            .map(|raw| raw.module)
            .collect();
        assert_eq!(named, ["http", "db.open"]);
    }

    /// A call given a block with no brackets (`build { b => … }`,
    /// `v.each { x => … }`) is a call: the grammar reads the name and then
    /// a block of its own, which is put together again here. A block that
    /// takes nothing, or one on a later line, is its own.
    #[test]
    fn a_blood_call_given_a_block_is_a_call() {
        let src = "namespace t;\n\nfn build(f: fn(u64) -> u64) -> u64 { f(1) }\n\nfn step(n: u64) -> u64 { n }\n\nfn uses(v: Vec<u64>) -> u64 {\n    let doc = build { b => step(b) }\n    v.sort_by_key { x => 100 - x }\n    let later = step\n    {\n        step(2)\n    }\n    doc\n}\n";
        let located = crate::outline::extract_located(src, "blood");
        let tree = parse(src, Lang::Blood).unwrap();
        assert!(!tree.root_node().has_error(), "the sample is read whole");
        let calls: Vec<(usize, String, bool)> = super::calls(tree.root_node(), src, &located)
            .into_iter()
            .filter(|c| c.caller.as_deref() == Some("uses"))
            .map(|c| (c.line, c.callee, c.method))
            .collect();
        assert_eq!(
            calls,
            [
                (8, "build".to_string(), false),
                (8, "step".to_string(), false),
                (9, "sort_by_key".to_string(), true),
                (12, "step".to_string(), false),
            ]
        );
    }

    /// A test's title is the whole of it, as Blood reads it: its escapes
    /// decoded, `$$` a dollar. One with a quote in it was cut at the
    /// quote, and one beginning with an escape was no test at all.
    #[test]
    fn a_blood_tests_title_is_read_as_blood_reads_it() {
        for (quoted, title) in [
            ("\"adds\" {", Some("adds")),
            (
                "\"remove_all(\\\"link/\\\") on $$HOME\" {",
                Some("remove_all(\"link/\") on $HOME"),
            ),
            ("\"\\\\p{Is} resolves\"", Some("\\p{Is} resolves")),
            (
                "\"costs $5, $name and ${n}\"",
                Some("costs $5, $name and ${n}"),
            ),
            ("\"tab\\there \\u{41}\"", Some("tab\there A")),
            ("\"never closed", None),
            ("adds", None),
        ] {
            assert_eq!(super::test_title(quoted).as_deref(), title, "{quoted}");
        }
        let src = "namespace t;\n\nfn total(n: u64) -> u64 { n }\n\ntest \"remove_all(\\\"link/\\\") on $$HOME\" { total(1) }\n\n@tag(\"slow\")\nprop \"\\\\p{Is} resolves\" (n: u64) { total(n) }\n";
        let tests: Vec<(String, usize)> = crate::outline::extract(src, "blood")
            .into_iter()
            .filter(|s| s.kind == "test")
            .map(|s| (s.name, s.line))
            .collect();
        assert_eq!(
            tests,
            [
                ("remove_all(\"link/\") on $HOME".to_string(), 5),
                ("\\p{Is} resolves".to_string(), 8),
            ]
        );
        // Each test's calls are its own.
        let located = crate::outline::extract_located(src, "blood");
        let tree = parse(src, Lang::Blood).unwrap();
        let callers: Vec<Option<String>> = super::calls(tree.root_node(), src, &located)
            .into_iter()
            .map(|c| c.caller)
            .collect();
        assert_eq!(
            callers,
            [
                Some("remove_all(\"link/\") on $HOME".to_string()),
                Some("\\p{Is} resolves".to_string()),
            ]
        );
    }

    /// An `else if` is on its `if`'s level, however long the chain: a flat
    /// four-way choice is four ways, one deep. And what is declared `priv`
    /// is private behind any attribute, one whose arguments hold an item's
    /// word too.
    #[test]
    fn a_blood_else_if_chain_is_one_level_deep() {
        let src = "namespace t;\n\nfn chain(a: u64) -> u64 {\n    if a == 1 { 1 } else if a == 2 { 2 } else if a == 3 { 3 } else if a == 4 { 4 } else { 0 }\n}\n";
        let tree = parse(src, Lang::Blood).unwrap();
        assert_eq!(super::decisions(tree.root_node()), (4, 1));
        let nested = "namespace t;\n\nfn deep(a: u64) -> u64 {\n    if a == 1 { if a == 2 { 2 } else { 3 } } else { 0 }\n}\n";
        let tree = parse(nested, Lang::Blood).unwrap();
        assert_eq!(super::decisions(tree.root_node()), (2, 2));
        for (decl, public) in [
            ("pub fn a()", true),
            ("fn a()", true),
            ("priv fn a()", false),
            ("@inline(always) @overflow(wrap) priv fn a()", false),
            (
                "@std.Json(tag: \"type\", rename: \"a)b\")\npriv enum Event {",
                false,
            ),
            ("@std.Json(tag: \"type\")\npub enum Event {", true),
        ] {
            assert_eq!(super::is_public(decl), public, "{decl}");
        }
    }

    /// Where this machine's `blood` is found, as the language server's
    /// program is looked for: by hand.
    #[test]
    #[ignore = "by hand: where Blood's program is found on this machine"]
    fn print_where_blood_is() {
        eprintln!(
            "blood: {:?}",
            crate::lsp::store::find_on_path_unresolved("blood")
        );
    }

    /// What is declared `priv` is its file's; everything else is public.
    #[test]
    fn a_blood_declaration_is_public_unless_it_says_priv() {
        assert!(super::is_public("pub fn sum(lines: Vec<Line>) -> u64"));
        assert!(super::is_public("fn price(l: Self) -> u64"));
        assert!(super::is_public("@derive(Eq)\npub struct Line"));
        assert!(!super::is_public("priv fn first() -> Line"));
        assert!(!super::is_public("@inline priv fn tax(n: u64) -> u64"));
        assert!(super::is_public("pub fn priv_of(n: u64) -> u64"));
    }

    /// Prints the tree of the Blood file `BLOOD_DUMP` names.
    /// `BLOOD_DUMP=<file> cargo test -p clew-core --lib dump_blood_tree --
    /// --ignored --nocapture`
    #[test]
    #[ignore = "prints the tree of the file BLOOD_DUMP names"]
    fn dump_blood_tree() {
        let Ok(path) = std::env::var("BLOOD_DUMP") else {
            return;
        };
        let text = std::fs::read_to_string(path).unwrap();
        let tree = parse(&text, Lang::Blood).unwrap();
        fn show(node: tree_sitter::Node, field: Option<&str>, depth: usize, text: &str) {
            if !node.is_named() && field.is_none() {
                return;
            }
            let said: String = if node.child_count() == 0 {
                text[node.byte_range()].chars().take(40).collect()
            } else {
                String::new()
            };
            println!(
                "{}{}{} {}",
                "  ".repeat(depth),
                field.map(|f| format!("{f}: ")).unwrap_or_default(),
                node.kind(),
                said
            );
            let mut cursor = node.walk();
            for (i, child) in node.children(&mut cursor).enumerate() {
                show(child, node.field_name_for_child(i as u32), depth + 1, text);
            }
        }
        show(tree.root_node(), None, 0, &text);
    }

    /// Prints what Clew reads of the Blood file `BLOOD_DUMP` names: its
    /// outline, its calls, what it names of other namespaces, and where
    /// each of its functions is.
    #[test]
    #[ignore = "prints what is read of the file BLOOD_DUMP names"]
    fn print_what_a_blood_file_says() {
        let Ok(path) = std::env::var("BLOOD_DUMP") else {
            return;
        };
        let text = std::fs::read_to_string(path).unwrap();
        let located = crate::outline::extract_located(&text, "blood");
        for l in &located {
            println!(
                "{:>4} {:<9} {:<28} of {:?} body {:?}",
                l.symbol.line, l.symbol.kind, l.symbol.name, l.owner.member_of, l.body
            );
        }
        let tree = parse(&text, Lang::Blood).unwrap();
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == "fn_item" {
                println!(
                    "ways {:>4} {:?}",
                    node.start_position().row + 1,
                    super::decisions(node)
                );
            }
            let mut cursor = node.walk();
            stack.extend(node.named_children(&mut cursor));
        }
        for c in super::calls(tree.root_node(), &text, &located) {
            println!(
                "call {:>4} {:?} -> {} method {} through {:?}",
                c.line, c.caller, c.callee, c.method, c.qualifier
            );
        }
        for i in super::imports(tree.root_node(), &text) {
            println!("names {:>4} {} {}", i.line, i.module, i.is_mod_decl);
        }
        println!("{:?}", super::context(&text));
    }

    /// Runs the query `BLOOD_QUERY` over the Blood file `BLOOD_DUMP` names
    /// and prints what each capture takes.
    #[test]
    #[ignore = "runs the query BLOOD_QUERY over the file BLOOD_DUMP names"]
    fn run_a_blood_query() {
        use tree_sitter::StreamingIterator;
        let (Ok(path), Ok(said)) = (std::env::var("BLOOD_DUMP"), std::env::var("BLOOD_QUERY"))
        else {
            return;
        };
        let text = std::fs::read_to_string(path).unwrap();
        let tree = parse(&text, Lang::Blood).unwrap();
        let query = tree_sitter::Query::new(&Lang::Blood.grammar(), &said).unwrap();
        let mut cursor = tree_sitter::QueryCursor::new();
        let mut matches = cursor.matches(&query, tree.root_node(), text.as_bytes());
        while let Some(m) = matches.next() {
            for c in m.captures {
                println!(
                    "{}:{} @{} {}",
                    c.node.start_position().row + 1,
                    m.pattern_index,
                    query.capture_names()[c.index as usize],
                    text[c.node.byte_range()].lines().next().unwrap_or("")
                );
            }
        }
    }

    /// Reads every `.blood` file under `BLOOD_SWEEP_DIR` and says what the
    /// grammar could not: the files with errors, how much of each is under
    /// one, and how long the slowest took. `BLOOD_SWEEP_QUIET` leaves the
    /// files out and keeps the count.
    /// `BLOOD_SWEEP_DIR=<folder> cargo test -p clew-core --lib
    /// sweep_real_blood -- --ignored --nocapture`
    #[test]
    #[ignore = "reads a folder of real Blood named by BLOOD_SWEEP_DIR"]
    fn sweep_real_blood() {
        let Ok(dir) = std::env::var("BLOOD_SWEEP_DIR") else {
            return;
        };
        let quiet = std::env::var("BLOOD_SWEEP_QUIET").is_ok();
        let mut files = Vec::new();
        let mut stack = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "blood") {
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
            let Some(tree) = parse(&text, Lang::Blood) else {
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
            // `BLOOD_SWEEP_NAMES=n,cfg`: where a file names a path
            // beginning so — a local taken for a namespace, to be found.
            if let Ok(firsts) = std::env::var("BLOOD_SWEEP_NAMES") {
                let firsts: Vec<&str> = firsts.split(',').collect();
                for named in super::imports(tree.root_node(), &text) {
                    let first = named.module.split('.').next().unwrap_or("");
                    if !named.is_mod_decl && firsts.contains(&first) {
                        println!(
                            "NAMES {} at {}:{}",
                            named.module,
                            path.display(),
                            named.line
                        );
                    }
                }
            }
            if errors.is_empty() {
                clean += 1;
                continue;
            }
            errors.sort();
            let under: usize = errors.iter().map(|e| e.1).sum();
            bad_bytes += under;
            if quiet {
                continue;
            }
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
}
