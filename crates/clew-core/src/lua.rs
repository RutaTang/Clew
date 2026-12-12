//! Lua as Clew reads it: its highlighting and outline queries, its docs,
//! what a file loads, and what the project graphs take from a file.
//!
//! Lua has no classes and no modules of its own, only tables: a module is
//! the table a file returns (`local M = {} … return M`), a class a table
//! its instances take their methods from (`Cart.__index = Cart`,
//! `setmetatable(obj, Cart)`), or one a library makes (`class('Cart')`).
//! So a function belongs to the table its name is written through
//! (`function Cart:add`, `function M.f`, `M.f = function`, a field of a
//! table constructor), and a call says what it was made through: a module
//! a `require` gave a name (`util.round(x)`), a table by its name
//! (`Item.total(self)`), `self`, a value built from a class (`local c =
//! Cart.new()`), or nothing known. The graph links each to definitions
//! once every file is read ([`crate::projectcalls`]).
//!
//! What is read reliably, and so feeds the outline, the call graph and the
//! Type Graph: tables with `__index` or a metatable, `setmetatable(X, {
//! __index = Base })`, middleclass's `class('B', A)` and `A:subclass('B')`,
//! Penlight's `class(A)` and `class.B(A)`, classic's `A:extend()`, and
//! LuaLS's `---@class B : A`. A class made any other way (a table filled
//! in a loop, `rawset`, a metatable built elsewhere) is read as a table.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use crate::imports::RawImport;
use crate::outline::Located;
use crate::projectcalls::{CallSite, Receiver};

/// Lua's highlights, for tree-sitter-lua, whose own query names its
/// captures as Neovim does: keywords, operators, declarations, calls,
/// members, a variable's attribute (`<const>`, `<close>`), labels and
/// literals. Later patterns win (see `highlight::Lang::highlight_parts`).
pub const HIGHLIGHTS: &str = r##"
(identifier) @variable
((identifier) @constant
  (#match? @constant "^[A-Z][A-Z_0-9]*$"))
((identifier) @variable.builtin
  (#eq? @variable.builtin "self"))
(vararg_expression) @variable.parameter

(binary_expression operator: _ @operator)
(unary_expression operator: _ @operator)
["=" "~=" "==" "<=" ">=" "<" ">" ".." "+" "-" "*" "/" "//" "%" "^" "#" "&" "|" "~" "<<" ">>"] @operator

[
  "and" "do" "else" "elseif" "end" "for" "function" "global" "goto"
  "if" "in" "local" "not" "or" "repeat" "return" "then" "until" "while"
] @keyword
(break_statement) @keyword

[";" ":" "," "."] @punctuation.delimiter
["(" ")" "[" "]" "{" "}"] @punctuation.bracket

(nil) @constant.builtin
[(true) (false)] @constant.builtin
(number) @number
(string) @string
(escape_sequence) @string.escape

(label_statement (identifier) @label)
"::" @punctuation.delimiter
(goto_statement (identifier) @label)

(attribute "<" @punctuation.bracket (identifier) @attribute ">" @punctuation.bracket)

(parameters (identifier) @variable.parameter)

(field name: (identifier) @property)
(dot_index_expression field: (identifier) @property)

(dot_index_expression
  table: (identifier) @module
  (#any-of? @module "string" "table" "math" "os" "io" "coroutine" "debug" "utf8" "package" "bit32"))

(function_call name: (identifier) @function)
(function_call name: (dot_index_expression field: (identifier) @function.method))
(function_call name: (method_index_expression method: (identifier) @function.method))
(function_call
  name: (identifier) @function.builtin
  (#any-of? @function.builtin
    "assert" "collectgarbage" "dofile" "error" "getfenv" "getmetatable" "ipairs" "load"
    "loadfile" "loadstring" "module" "next" "pairs" "pcall" "print" "rawequal" "rawget"
    "rawlen" "rawset" "require" "select" "setfenv" "setmetatable" "tonumber" "tostring"
    "type" "unpack" "warn" "xpcall"))

(function_declaration name: (identifier) @function.definition)
(function_declaration name: (dot_index_expression field: (identifier) @function.definition))
(function_declaration name: (method_index_expression method: (identifier) @function.definition))
(assignment_statement
  (variable_list . name: [
    (identifier) @function.definition
    (dot_index_expression field: (identifier) @function.definition)
  ])
  (expression_list . value: (function_definition)))
(field name: (identifier) @function.definition value: (function_definition))

[(comment) (hash_bang_line)] @comment
"##;

/// The Lua outline: each function by the name it is called by — a
/// `local function`, a global one, a table's (`function M.f`, `M.f =
/// function`, a field of a table constructor) and a method (`function
/// Cart:add`); the tables a file declares at its top level, each a class,
/// its module or a constant ([`table_kind`]), and the classes a library
/// makes (`class('Cart')`, `Base:subclass('Cart')`); and busted's groups
/// and tests, each by its title.
pub const TAGS: &str = r#"
(function_declaration name: (identifier) @name) @definition.function
(function_declaration
  name: (dot_index_expression field: (identifier) @name)) @definition.function
(function_declaration
  name: (method_index_expression method: (identifier) @name)) @definition.method
(assignment_statement
  (variable_list . name: [
    (identifier) @name
    (dot_index_expression field: (identifier) @name)
  ])
  (expression_list . value: (function_definition))) @definition.function
(field name: (identifier) @name value: (function_definition)) @definition.function

(chunk
  (variable_declaration
    (assignment_statement
      (variable_list . name: (identifier) @name)
      (expression_list . value: (table_constructor)))) @definition.constant)
(chunk
  (assignment_statement
    (variable_list . name: (identifier) @name)
    (expression_list . value: (table_constructor))) @definition.constant)
(chunk
  (variable_declaration
    (assignment_statement
      (variable_list . name: (identifier) @name)
      (expression_list . value: (dot_index_expression field: (identifier) @_field))))
  @definition.constant
  (#match? @_field "^[A-Z]"))
(chunk
  (variable_declaration
    (assignment_statement
      (variable_list . name: (identifier) @name)
      (expression_list . value: (function_call
        name: [
          (identifier) @_maker
          (method_index_expression method: (identifier) @_maker)
        ])))) @definition.class
  (#any-of? @_maker "setmetatable" "class" "subclass" "extend"))
(chunk
  (assignment_statement
    (variable_list . name: [
      (identifier) @name
      (dot_index_expression field: (identifier) @name)
    ])
    (expression_list . value: (function_call
      name: [
        (identifier) @_maker
        (method_index_expression method: (identifier) @_maker)
      ]))) @definition.class
  (#any-of? @_maker "setmetatable" "class" "subclass" "extend"))

(function_call
  name: (identifier) @_fn
  arguments: (arguments . (string content: (string_content) @name) (function_definition))
  (#any-of? @_fn "describe" "context" "insulate" "expose")) @definition.suite
(function_call
  name: (identifier) @_fn
  arguments: (arguments . (string content: (string_content) @name))
  (#any-of? @_fn "it" "pending" "spec" "test")) @definition.test
"#;

/// The import query: every call, the ones that load code picked out by
/// [`imports`].
pub const IMPORT_QUERY: &str = "(function_call) @call";

/// Prefix of a file `dofile` or `loadfile` runs (`file:tools/gen.lua`),
/// where a `require` names a module (`a.b`).
pub const FILE: &str = "file:";

/// Prefix of what a call is made through when a `require` gave it
/// ([`CallSite::qualifier`], a [`Receiver::Type`]): `require:a.b` — the
/// module's file, and the table it returns.
pub const REQUIRED: &str = "require:";

/// The functions Lua gives every chunk, and its standard library's
/// tables: a call of one is none of the project's.
pub const BUILTINS: &[&str] = &[
    "assert",
    "collectgarbage",
    "dofile",
    "error",
    "getfenv",
    "getmetatable",
    "ipairs",
    "load",
    "loadfile",
    "loadstring",
    "module",
    "next",
    "pairs",
    "pcall",
    "print",
    "rawequal",
    "rawget",
    "rawlen",
    "rawset",
    "require",
    "select",
    "setfenv",
    "setmetatable",
    "tonumber",
    "tostring",
    "type",
    "unpack",
    "warn",
    "xpcall",
];

/// The standard library's tables (and LuaJIT's): `string.format(…)` is
/// the library's, unless the file names a table of its own so.
const LIBRARY_TABLES: &[&str] = &[
    "string",
    "table",
    "math",
    "os",
    "io",
    "coroutine",
    "debug",
    "utf8",
    "package",
    "bit32",
    "bit",
    "jit",
    "ffi",
];

/// Most imports read from one file (a generated file can be all `require`s).
const MAX_IMPORTS: usize = 10_000;

/// Longest module name or path kept, in bytes.
const MAX_IMPORT_LEN: usize = 1024;

fn text<'a>(node: Node, src: &'a str) -> &'a str {
    src.get(node.byte_range()).unwrap_or("")
}

fn line_of(node: Node) -> usize {
    node.start_position().row + 1
}

fn named_children(node: Node) -> Vec<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

/// What a string literal says, where it writes it out whole: `"a.b"`,
/// `'a.b'`, `[[a.b]]` — none with an escape in it.
fn string_value(node: Node, src: &str) -> Option<String> {
    if node.kind() != "string" {
        return None;
    }
    let value = node
        .child_by_field_name("content")
        .map_or("", |c| text(c, src));
    (!value.contains('\\') && !value.contains('\n')).then(|| value.to_string())
}

/// The name a call is made by, when it is a plain name (`require`, `f`).
fn called_name<'a>(call: Node, src: &'a str) -> Option<&'a str> {
    global_name(call.child_by_field_name("name")?, src)
}

/// The name `node` is, written plain or through the globals' table:
/// `require`, `_G.require` (as a module that keeps its own environment
/// writes it).
fn global_name<'a>(node: Node, src: &'a str) -> Option<&'a str> {
    match node.kind() {
        "identifier" => Some(text(node, src)),
        "dot_index_expression"
            if node
                .child_by_field_name("table")
                .is_some_and(|t| t.kind() == "identifier" && text(t, src) == "_G") =>
        {
            Some(text(node.child_by_field_name("field")?, src))
        }
        _ => None,
    }
}

/// A call's arguments, each an expression (`require "x"` passes its one
/// string).
fn arguments(call: Node) -> Vec<Node> {
    call.child_by_field_name("arguments")
        .map(|a| match a.named_child(0) {
            Some(only)
                if matches!(only.kind(), "string" | "table_constructor")
                    && a.child(0) == Some(only) =>
            {
                vec![only]
            }
            _ => named_children(a)
                .into_iter()
                .filter(|c| c.kind() != "comment")
                .collect(),
        })
        .unwrap_or_default()
}

/// The module a call loads, when it is a `require` of a name written out
/// (`require("a.b")`, `require "a.b"`, `pcall(require, "a.b")`), or the
/// file it runs (`dofile("x.lua")`, `loadfile("x.lua")`, [`FILE`]).
fn loaded(call: Node, src: &str) -> Option<String> {
    let args = arguments(call);
    let found = match called_name(call, src)? {
        "require" => string_value(*args.first()?, src)?,
        "pcall" | "xpcall"
            if args
                .first()
                .is_some_and(|f| global_name(*f, src) == Some("require")) =>
        {
            let at = if called_name(call, src) == Some("xpcall") {
                2
            } else {
                1
            };
            string_value(*args.get(at)?, src)?
        }
        "dofile" | "loadfile" => format!("{FILE}{}", string_value(*args.first()?, src)?),
        _ => return None,
    };
    let bare = found.strip_prefix(FILE).unwrap_or(&found);
    (!bare.trim().is_empty() && found.len() <= MAX_IMPORT_LEN).then_some(found)
}

/// What a Lua file loads: each module it `require`s by a name written out
/// — in a `pcall` too, as code that falls back when a library is missing
/// does — and each file `dofile` or `loadfile` runs ([`FILE`]). A name
/// computed at run time (`require(prefix .. "x")`) names none.
pub fn imports(root: Node, src: &str) -> Vec<RawImport> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if out.len() >= MAX_IMPORTS {
            break;
        }
        if node.kind() == "function_call"
            && let Some(module) = loaded(node, src)
        {
            out.push(RawImport {
                module,
                line: line_of(node),
                is_mod_decl: false,
            });
        }
        stack.extend(named_children(node));
    }
    out.sort_by_key(|raw| raw.line);
    out
}

/// How an import reads as the code that wrote it: `require "a.b"`,
/// `dofile "x.lua"`.
pub fn statement(module: &str) -> String {
    match module.strip_prefix(FILE) {
        Some(path) => format!("dofile \"{path}\""),
        None => format!("require \"{module}\""),
    }
}

/// The files `require` looks for a module in, from a root of the search
/// path, as Lua's default `package.path` has them: `a.b` is `a/b.lua`,
/// else `a/b/init.lua`.
pub fn module_files(module: &str) -> [String; 2] {
    let path = module.replace('.', "/");
    [format!("{path}.lua"), format!("{path}/init.lua")]
}

/// The last name of a table written as a name or a path (`M`, `M.handlers`
/// as `handlers`).
fn table_name(node: Node, src: &str) -> Option<String> {
    match node.kind() {
        "identifier" => Some(text(node, src).to_string()),
        "dot_index_expression" => node
            .child_by_field_name("field")
            .map(|f| text(f, src).to_string()),
        _ => None,
    }
}

/// The name a table constructor is bound to: `T` of `local T = { … }`,
/// `handlers` of `M.handlers = { … }` — and of `local Cart = class { … }`,
/// the class a call makes of it.
fn bound_name(table: Node, src: &str) -> Option<String> {
    let mut at = table;
    let mut parent = table.parent()?;
    while matches!(
        parent.kind(),
        "arguments" | "function_call" | "parenthesized_expression"
    ) {
        at = parent;
        parent = parent.parent()?;
    }
    if parent.kind() != "expression_list" {
        return None;
    }
    let index = named_children(parent).iter().position(|c| *c == at)?;
    let assignment = parent.parent()?;
    let names = assignment
        .child_by_field_name("name")
        .and_then(|n| n.parent())
        .or_else(|| {
            named_children(assignment)
                .into_iter()
                .find(|c| c.kind() == "variable_list")
        })?;
    let names: Vec<Node> = named_children(names)
        .into_iter()
        .filter(|c| c.kind() != "attribute")
        .collect();
    table_name(*names.get(index)?, src)
}

/// The table a function definition belongs to, by its last name: `Cart` of
/// `function Cart:add` and `function Cart.new`, `M` of `M.f = function`,
/// `handlers` of `M.handlers.run = function`, `T` of `local T = { run =
/// function … }`. None for a function of no table.
pub fn member_of(def: Node, src: &str) -> Option<String> {
    match def.kind() {
        "function_declaration" => {
            let name = def.child_by_field_name("name")?;
            match name.kind() {
                "dot_index_expression" | "method_index_expression" => {
                    table_name(name.child_by_field_name("table")?, src)
                }
                _ => None,
            }
        }
        "assignment_statement" => {
            let list = named_children(def)
                .into_iter()
                .find(|c| c.kind() == "variable_list")?;
            let first = list.named_child(0)?;
            match first.kind() {
                "dot_index_expression" => table_name(first.child_by_field_name("table")?, src),
                _ => None,
            }
        }
        "field" => {
            let table = def.parent().filter(|p| p.kind() == "table_constructor")?;
            bound_name(table, src)
        }
        _ => None,
    }
}

/// The definition a function belongs to: a `function_declaration`, or the
/// assignment or the table field holding a function's value.
fn definition_of(function: Node) -> Option<Node> {
    match function.kind() {
        "function_declaration" => Some(function),
        "function_definition" => {
            let parent = function.parent()?;
            match parent.kind() {
                "field" => Some(parent),
                "expression_list" => parent
                    .parent()
                    .filter(|p| p.kind() == "assignment_statement"),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The table the function around `node` belongs to ([`member_of`]).
pub fn owner_of(node: Node, src: &str) -> Option<String> {
    let mut cur = Some(node);
    while let Some(n) = cur {
        if matches!(n.kind(), "function_declaration" | "function_definition") {
            return definition_of(n).and_then(|def| member_of(def, src));
        }
        cur = n.parent();
    }
    None
}

/// Whether a definition is its file's alone: a `local function`, a `local
/// f = function`, a `local` table.
pub fn is_local(def: Node) -> bool {
    match def.kind() {
        "function_declaration" => def.child(0).is_some_and(|k| k.kind() == "local"),
        "assignment_statement" => def
            .parent()
            .is_some_and(|p| p.kind() == "variable_declaration"),
        "variable_declaration" => def.child(0).is_some_and(|k| k.kind() == "local"),
        _ => false,
    }
}

/// A definition's whole statement (`local f = function … end`, its `local`
/// too) and its function's body, where a value holds the function.
pub fn declaration_and_body(def: Node) -> (Node, Option<Node>) {
    let declaration = match def.parent() {
        Some(p) if def.kind() == "assignment_statement" && p.kind() == "variable_declaration" => p,
        _ => def,
    };
    let function = match def.kind() {
        "function_declaration" => Some(def),
        "field" => def
            .child_by_field_name("value")
            .filter(|v| v.kind() == "function_definition"),
        "assignment_statement" => named_children(def)
            .into_iter()
            .find(|c| c.kind() == "expression_list")
            .and_then(|list| list.named_child(0))
            .filter(|v| v.kind() == "function_definition"),
        _ => None,
    };
    (
        declaration,
        function.and_then(|f| f.child_by_field_name("body")),
    )
}

/// Whether `word` stands in `src` at `at` as a whole name.
fn whole_word(src: &str, at: usize, word: &str) -> bool {
    let is_name = |c: char| c == '_' || c.is_alphanumeric();
    !src[..at].ends_with(is_name) && !src[at + word.len()..].starts_with(is_name)
}

/// Whether `src` says, anywhere, that `name` is a class: its instances
/// look their methods up in it (`name.__index = …`, `__index = name`), a
/// value takes it for its metatable (`setmetatable(obj, name)`), or it has
/// a method of its own (`function name:m`).
fn said_a_class(name: &str, src: &str) -> bool {
    let at_word = |pattern: &str, offset: usize| {
        src.match_indices(pattern)
            .any(|(at, _)| whole_word(src, at + offset, name))
    };
    let indexed = at_word(&format!("{name}.__index"), 0);
    let method = at_word(&format!("function {name}:"), "function ".len());
    let index_of = ["__index = ", "__index="]
        .iter()
        .any(|before| at_word(&format!("{before}{name}"), before.len()));
    // (`setmetatable(obj, name)`, on one line.)
    let metatable = [", ", ","].iter().any(|before| {
        src.match_indices(&format!("{before}{name})"))
            .any(|(at, _)| {
                whole_word(src, at + before.len(), name)
                    && src[..at]
                        .rfind("setmetatable(")
                        .is_some_and(|open| !src[open..at].contains('\n'))
            })
    });
    indexed || method || index_of || metatable
}

/// What a table a file declares at its top level is: a `class` its
/// instances take their methods from ([`said_a_class`]), the `module` the
/// file returns, or a `constant`.
pub fn table_kind(def: Node, name: &str, src: &str) -> &'static str {
    // A table named from another's (`local Map = stdmt.Map`, Penlight's) is
    // the file's own only where the file gives it functions; else it is a
    // name for one another file makes (`local Item = require("a").Item`).
    if aliased(def) && !gives_functions(name, src) {
        return "constant";
    }
    if said_a_class(name, src) {
        return "class";
    }
    let root = {
        let mut top = def;
        while let Some(p) = top.parent() {
            top = p;
        }
        top
    };
    if returned_names(root, src).iter().any(|n| n == name) {
        return "module";
    }
    "constant"
}

/// Whether a top-level definition's value is a field of another table
/// (`stdmt.Map`).
fn aliased(def: Node) -> bool {
    let mut stack = vec![def];
    while let Some(n) = stack.pop() {
        if n.kind() == "expression_list" {
            return n
                .named_child(0)
                .is_some_and(|v| v.kind() == "dot_index_expression");
        }
        stack.extend(named_children(n));
    }
    false
}

/// Whether `src` defines a function of the table `name` (`function
/// name:m`, `function name.f`).
fn gives_functions(name: &str, src: &str) -> bool {
    ["function {name}:", "function {name}."]
        .iter()
        .any(|shape| {
            let pattern = shape.replace("{name}", name);
            src.match_indices(&pattern)
                .any(|(at, _)| whole_word(src, at + "function ".len(), name))
        })
}

/// The names a chunk's own `return` gives back: `M` of `return M`.
fn returned_names(root: Node, src: &str) -> Vec<String> {
    named_children(root)
        .into_iter()
        .filter(|c| c.kind() == "return_statement")
        .flat_map(|r| named_children(r))
        .filter(|c| c.kind() == "expression_list")
        .flat_map(|list| list.named_child(0))
        .filter(|v| v.kind() == "identifier")
        .map(|v| text(v, src).to_string())
        .collect()
}

/// Whether the function `name` is a LuaUnit test: one whose name starts
/// with `test`, in any case (`function TestCart:testSum`, a global
/// `function test_sum`), in a file that loads `luaunit`. The outline knows
/// the name alone, not its table: [`luaunit_tests`] reads both.
pub fn is_luaunit_test(lines: &[&str], name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("test") && loads_luaunit(lines)
}

/// Whether a file loads LuaUnit (`require('luaunit')`, `pcall(require,
/// "luaunit")`).
pub fn loads_luaunit(lines: &[&str]) -> bool {
    lines.iter().any(|l| {
        let t = l.trim_start();
        !t.starts_with("--")
            && t.contains("require")
            && (t.contains("\"luaunit\"") || t.contains("'luaunit'"))
    })
}

/// The last line (0-based) of what opens on line `start`: the first line
/// after it at its indent reading `end` (`end)`, `end,`), or the line itself
/// where it closes there.
fn block_end(lines: &[&str], start: usize) -> usize {
    let own = lines[start].len() - lines[start].trim_start().len();
    let opened = lines[start].trim_end();
    if opened.ends_with("end") || opened.ends_with("end)") {
        return start;
    }
    lines
        .iter()
        .enumerate()
        .skip(start + 1)
        .find(|(_, l)| {
            let t = l.trim_start();
            l.len() - t.len() == own && t.starts_with("end")
        })
        .map_or(start, |(i, _)| i)
}

/// A name LuaUnit takes for a test's or a test class's: one starting with
/// `test`, in any case.
fn test_named(name: &str) -> bool {
    name.get(..4)
        .is_some_and(|p| p.eq_ignore_ascii_case("test"))
}

/// LuaUnit's tests in a file that loads it: a global function `testX`, a
/// test class's (a global table `TestX`) methods `testY`, the class a
/// group of its own — each named as `lua file.lua TestX.testY` names it.
pub fn luaunit_tests(lines: &[&str]) -> Vec<crate::runnables::Runnable> {
    use crate::runnables::{Runnable, RunnableKind};
    if !loads_luaunit(lines) {
        return Vec::new();
    }
    let word = |s: &str| -> String {
        s.chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect()
    };
    let mut out: Vec<Runnable> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        // At the file's top level: a global.
        if line.starts_with([' ', '\t']) {
            continue;
        }
        if let Some(rest) = line.strip_prefix("function ") {
            let first = word(rest);
            let after = &rest[first.len()..];
            let (scopes, name) = match after.strip_prefix([':', '.']) {
                Some(member) => (vec![first.clone()], word(member)),
                None => (Vec::new(), first.clone()),
            };
            if !test_named(&name) || !scopes.iter().all(|s| test_named(s)) {
                continue;
            }
            out.push(Runnable {
                kind: RunnableKind::Test,
                name,
                line: i + 1,
                span: (i + 1, block_end(lines, i) + 1),
                scopes,
            });
            continue;
        }
        // `TestCart = {}`: the class.
        let name = word(line);
        let rest = line[name.len()..].trim_start();
        if test_named(&name) && rest.starts_with('=') && !rest.starts_with("==") {
            let value = rest[1..].trim_start();
            if value.starts_with('{') || value.starts_with("class") {
                out.push(Runnable {
                    kind: RunnableKind::Tests,
                    name,
                    line: i + 1,
                    span: (i + 1, i + 1),
                    scopes: Vec::new(),
                });
            }
        }
    }
    out
}

/// The 1-based line a Lua file runs as a program from: its top-level guard
/// against being loaded by `require` (`if not pcall(debug.getlocal, 4, 1)
/// then`, `if arg and arg[0]:match(…) then`).
pub fn main_line(lines: &[&str]) -> Option<usize> {
    lines
        .iter()
        .position(|l| {
            l.starts_with("if ") && (l.contains("pcall(debug.getlocal") || l.contains("arg[0]"))
        })
        .map(|i| i + 1)
}

/// What busted's `--filter` (a Lua pattern sought in a test's full name:
/// its groups' and its own, with spaces between) is given for a test, or
/// for a group — every test under it.
pub fn busted_filter(names: &[String], group: bool) -> String {
    let full = names.join(" ");
    let mut out = String::from("^");
    for c in full.chars() {
        if "^$()%.[]*+-?".contains(c) {
            out.push('%');
        }
        out.push(c);
    }
    out.push_str(if group { " " } else { "$" });
    out
}

/// A Lua file's API as the Docs page and the type graph read it: each
/// function a file's table or class has (`function Item:total()`, written
/// apart from its table) under that table's item, and each class's bases
/// ([`context`]) among its refs as [`crate::apidoc::BASE_REF`]s.
pub fn nest_members(
    items: Vec<clew_protocol::DocItem>,
    located: &[Located],
    source: &str,
) -> Vec<clew_protocol::DocItem> {
    let owner_at: HashMap<(usize, &str), &str> = located
        .iter()
        .filter_map(|l| {
            let owner = l.owner.member_of.as_deref()?;
            Some(((l.symbol.line, l.symbol.name.as_str()), owner))
        })
        .collect();
    let tables: HashSet<String> = items
        .iter()
        .filter(|i| matches!(i.kind.as_str(), "class" | "module"))
        .map(|i| i.name.clone())
        .collect();
    let mut members: HashMap<String, Vec<clew_protocol::DocItem>> = HashMap::new();
    let mut kept = Vec::with_capacity(items.len());
    for item in items {
        let owner = owner_at
            .get(&(item.line, item.name.as_str()))
            .filter(|o| tables.contains(**o));
        match owner {
            Some(owner) => members.entry(owner.to_string()).or_default().push(item),
            None => kept.push(item),
        }
    }
    let bases: HashMap<String, Vec<String>> =
        crate::highlight::parse(source, crate::highlight::Lang::Lua)
            .map(|tree| {
                context(tree.root_node(), source)
                    .types
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default();
    // A class's members, and a class among them its own (`Date.Interval`'s
    // methods under `Interval`, under `Date`). The first table of a name
    // takes them.
    fn attach(
        item: &mut clew_protocol::DocItem,
        members: &mut HashMap<String, Vec<clew_protocol::DocItem>>,
        bases: &HashMap<String, Vec<String>>,
        depth: usize,
    ) {
        if !matches!(item.kind.as_str(), "class" | "module") || depth > 8 {
            return;
        }
        if let Some(mine) = members.remove(&item.name) {
            item.children.extend(mine);
            item.children.sort_by_key(|c| c.line);
        }
        for child in &mut item.children {
            attach(child, members, bases, depth + 1);
        }
        for base in bases.get(&item.name).into_iter().flatten() {
            let said = format!("{}{base}", crate::apidoc::BASE_REF);
            if !item.refs.contains(&said) {
                item.refs.push(said);
            }
        }
    }
    for item in &mut kept {
        attach(item, &mut members, &bases, 0);
    }
    // (None is lost: what no table took stays where it was.)
    kept.extend(members.into_values().flatten());
    kept.sort_by_key(|i| i.line);
    kept
}

/// What a file says for the graph beyond its calls.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Context {
    /// Each class the file makes, with the classes it inherits from
    /// ([`crate::projectcalls::FileContext::types`]).
    pub types: Vec<(String, Vec<String>)>,
    /// The tables the file returns (`M` of `return M`): its module, which
    /// a `require` of it gives.
    pub returns: Vec<String>,
}

/// Whether `node` is inside a function: code run when it is called, not
/// when its file is loaded.
fn in_function(node: Node) -> bool {
    let mut cur = node.parent();
    while let Some(n) = cur {
        if matches!(n.kind(), "function_declaration" | "function_definition") {
            return true;
        }
        cur = n.parent();
    }
    false
}

/// The names a call's arguments give as plain names (`A` of `class('B',
/// A)`), past strings and `nil`.
fn named_arguments(call: Node, src: &str) -> Vec<String> {
    arguments(call)
        .into_iter()
        .filter_map(|a| table_name(a, src))
        .collect()
}

/// The class a call makes, and what it inherits from: middleclass's
/// `class('B', A)` and `A:subclass('B')`, Penlight's `class(A)`,
/// `class.B(A)` and `class(nil, nil, B)`, classic's `A:extend()`, and
/// `setmetatable({}, { __index = A })` — by the name it is bound to, else
/// the name it is given.
fn class_made(call: Node, src: &str) -> Option<(String, Vec<String>)> {
    let name = call.child_by_field_name("name")?;
    let args = arguments(call);
    let string_name = || args.iter().find_map(|a| string_value(*a, src));
    let bound = bound_name(call, src);
    match name.kind() {
        "identifier" => match text(name, src) {
            "class" => {
                let bases = named_arguments(call, src);
                match bound {
                    Some(bound) => Some((bound, bases)),
                    // Penlight's `class(base, c_arg, c)`: `c` is made the
                    // class, in place.
                    None if args.len() == 3 => {
                        let made = table_name(args[2], src)?;
                        let base = table_name(args[0], src).into_iter().collect();
                        Some((made, base))
                    }
                    None => {
                        let named = string_name()?;
                        Some((named, bases))
                    }
                }
            }
            "setmetatable" => {
                let (Some(&target), Some(&meta)) = (args.first(), args.get(1)) else {
                    return None;
                };
                if in_function(call) {
                    return None;
                }
                let made = match target.kind() {
                    "table_constructor" => bound?,
                    _ => table_name(target, src)?,
                };
                let base = match meta.kind() {
                    "table_constructor" => named_children(meta).into_iter().find_map(|f| {
                        let key = f.child_by_field_name("name")?;
                        (text(key, src) == "__index")
                            .then(|| table_name(f.child_by_field_name("value")?, src))
                            .flatten()
                    }),
                    _ => table_name(meta, src),
                };
                Some((made, base.into_iter().collect()))
            }
            _ => None,
        },
        // `class.B(A)`: Penlight's class named in place.
        "dot_index_expression" => {
            let table = name.child_by_field_name("table")?;
            (table.kind() == "identifier" && text(table, src) == "class").then(|| {
                let made = text(name.child_by_field_name("field")?, src).to_string();
                Some((made, named_arguments(call, src)))
            })?
        }
        "method_index_expression" => {
            let method = text(name.child_by_field_name("method")?, src);
            if !matches!(method, "subclass" | "extend") {
                return None;
            }
            let base = table_name(name.child_by_field_name("table")?, src)?;
            let made = bound.or_else(string_name)?;
            Some((made, vec![base]))
        }
        _ => None,
    }
}

/// LuaLS's `---@class Food : Item, Shape`: the class and its bases.
fn annotated_class(comment: &str) -> Option<(String, Vec<String>)> {
    // LuaLS's annotations are `---` comments; LDoc's `-- @class function`
    // says what kind of item a doc is of.
    let rest = comment.strip_prefix("---")?.trim_start();
    // (LDoc's `@classmod` is no class: it names the file's.)
    let rest = rest.strip_prefix("@class")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim_start();
    // (`---@class (exact) Food`.)
    let rest = match rest.strip_prefix('(') {
        Some(r) => r.split_once(')')?.1.trim_start(),
        None => rest,
    };
    let (name, bases) = match rest.split_once(':') {
        Some((name, bases)) => (name.trim(), bases),
        None => (rest.split_whitespace().next()?, ""),
    };
    let word = |w: &str| {
        !w.is_empty()
            && w.chars()
                .all(|c| c == '_' || c == '.' || c.is_alphanumeric())
    };
    if !word(name) {
        return None;
    }
    let last = |w: &str| w.rsplit('.').next().unwrap_or(w).to_string();
    let bases = bases
        .split(',')
        .map(|b| b.split_whitespace().next().unwrap_or(""))
        .filter(|b| word(b))
        .map(last)
        .collect();
    Some((last(name), bases))
}

/// Read what a file says for the graph ([`Context`]).
pub fn context(root: Node, src: &str) -> Context {
    let mut types: Vec<(String, Vec<String>)> = Vec::new();
    let mut add = |name: String, bases: Vec<String>| {
        if name == "self" || name.is_empty() {
            return;
        }
        match types.iter_mut().find(|(n, _)| *n == name) {
            Some((_, known)) => {
                for base in bases {
                    if base != name && !known.contains(&base) {
                        known.push(base);
                    }
                }
            }
            None => {
                let bases = bases.into_iter().filter(|b| *b != name).collect();
                types.push((name, bases));
            }
        }
    };
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "function_call" => {
                if let Some((made, bases)) = class_made(node, src) {
                    add(made, bases);
                }
            }
            // `Cart.__index = Cart`, at load time.
            "assignment_statement" if !in_function(node) => {
                let first = named_children(node)
                    .into_iter()
                    .find(|c| c.kind() == "variable_list")
                    .and_then(|l| l.named_child(0));
                if let Some(target) = first.filter(|t| t.kind() == "dot_index_expression")
                    && target
                        .child_by_field_name("field")
                        .is_some_and(|f| text(f, src) == "__index")
                    && let Some(table) = target
                        .child_by_field_name("table")
                        .and_then(|t| table_name(t, src))
                {
                    add(table, Vec::new());
                }
            }
            "comment" => {
                if let Some((made, bases)) = annotated_class(text(node, src)) {
                    add(made, bases);
                }
            }
            _ => {}
        }
        let children = named_children(node);
        stack.extend(children.into_iter().rev());
    }
    Context {
        types,
        returns: returned_names(root, src),
    }
}

/// What a name stands for where a call is made through it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    /// The method's own table: `self`.
    Own,
    /// A value built from a class (`local c = Cart.new()`), by the class's
    /// name — or the module a `require` gave ([`REQUIRED`]).
    Typed(String),
    /// A module a `require` gave: its file's table.
    Module(String),
    /// A table by its name (`M`, `M.handlers`): the file's own, or a
    /// global.
    Table(String),
    /// The standard library's (`string`, `table.insert`).
    Library,
    /// A value of no type read: a parameter, a field, a call's result.
    Unknown,
}

/// What a file binds by name, read once: the modules its `require`s give
/// a name, the functions it names apart from their table (`local insert
/// = tablex.insert`), and its classes.
struct Names {
    required: HashMap<String, String>,
    /// Names given the standard library's tables (`local strings =
    /// require "string"`).
    library: HashSet<String>,
    aliases: HashMap<String, (String, String)>,
    classes: HashSet<String>,
}

impl Names {
    fn read(root: Node, src: &str, classes: HashSet<String>) -> Names {
        let mut required = HashMap::new();
        let mut aliases = HashMap::new();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if node.kind() == "assignment_statement" {
                let parts = named_children(node);
                let names: Vec<Node> = parts
                    .iter()
                    .find(|c| c.kind() == "variable_list")
                    .map(|l| {
                        named_children(*l)
                            .into_iter()
                            .filter(|c| c.kind() == "identifier")
                            .collect()
                    })
                    .unwrap_or_default();
                let values: Vec<Node> = parts
                    .iter()
                    .find(|c| c.kind() == "expression_list")
                    .map(|l| named_children(*l))
                    .unwrap_or_default();
                // `local ok, x = pcall(require, "x")`: the module is the
                // second name's.
                if let ([_, second, ..], [only]) = (names.as_slice(), values.as_slice())
                    && only.kind() == "function_call"
                    && called_name(*only, src) == Some("pcall")
                    && let Some(module) = loaded(*only, src)
                {
                    required.insert(text(*second, src).to_string(), module);
                }
                for (name, value) in names.iter().zip(values.iter()) {
                    let name = text(*name, src).to_string();
                    match value.kind() {
                        "function_call" if called_name(*value, src) == Some("require") => {
                            if let Some(module) = loaded(*value, src) {
                                required.insert(name, module);
                            }
                        }
                        "dot_index_expression" => {
                            let table = value.child_by_field_name("table");
                            let field = value.child_by_field_name("field");
                            if let (Some(table), Some(field)) = (table, field)
                                && table.kind() == "identifier"
                            {
                                aliases.insert(
                                    name,
                                    (text(table, src).to_string(), text(field, src).to_string()),
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
            stack.extend(named_children(node));
        }
        // (A module's file named by a `.lua` path loads as `dofile`s do:
        // no `require` of it. `require "string"` gives the standard
        // library's own table.)
        let library = required
            .iter()
            .filter(|(_, m)| LIBRARY_TABLES.contains(&m.as_str()))
            .map(|(n, _)| n.clone())
            .collect();
        required.retain(|_, m: &mut String| {
            !m.starts_with(FILE) && !LIBRARY_TABLES.contains(&m.as_str())
        });
        Names {
            required,
            library,
            aliases,
            classes,
        }
    }
}

/// The names a function binds that hide the file's: its parameters, and
/// its locals — each with what it holds, where a constructor says.
fn bound_in(function: Node, src: &str, names: &Names) -> HashMap<String, Value> {
    let mut out = HashMap::new();
    if let Some(params) = function.child_by_field_name("parameters") {
        for p in named_children(params) {
            if p.kind() == "identifier" {
                out.insert(text(p, src).to_string(), Value::Unknown);
            }
        }
    }
    let Some(body) = function.child_by_field_name("body") else {
        return out;
    };
    let mut stack = vec![body];
    while let Some(node) = stack.pop() {
        match node.kind() {
            // (A function inside binds its own.)
            "function_definition" | "function_declaration" => continue,
            "variable_declaration" => {
                let parts = named_children(node);
                let assignment = parts.iter().find(|c| c.kind() == "assignment_statement");
                let list = match assignment {
                    Some(a) => named_children(*a)
                        .into_iter()
                        .find(|c| c.kind() == "variable_list"),
                    None => parts.iter().find(|c| c.kind() == "variable_list").copied(),
                };
                let values: Vec<Node> = assignment
                    .and_then(|a| {
                        named_children(*a)
                            .into_iter()
                            .find(|c| c.kind() == "expression_list")
                    })
                    .map(named_children)
                    .unwrap_or_default();
                let declared: Vec<Node> = list
                    .map(named_children)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|c| c.kind() == "identifier")
                    .collect();
                for (i, name) in declared.iter().enumerate() {
                    let value = values
                        .get(i)
                        .map_or(Value::Unknown, |v| built(*v, src, names));
                    out.insert(text(*name, src).to_string(), value);
                }
            }
            "for_generic_clause" | "for_numeric_clause" => {
                for name in named_children(node) {
                    if name.kind() == "identifier" {
                        out.insert(text(name, src).to_string(), Value::Unknown);
                    }
                    if name.kind() == "variable_list" {
                        for n in named_children(name) {
                            out.insert(text(n, src).to_string(), Value::Unknown);
                        }
                    }
                }
            }
            _ => {}
        }
        stack.extend(named_children(node));
    }
    out
}

/// What a value is when a constructor builds it: `Cart.new(…)`,
/// `Cart:new(…)`, `Cart(…)` of a class, `setmetatable(t, Cart)` — or of
/// a module's class (`Cart = require "shop.cart"`, [`REQUIRED`]).
fn built(value: Node, src: &str, names: &Names) -> Value {
    if value.kind() != "function_call" {
        return Value::Unknown;
    }
    let Some(name) = value.child_by_field_name("name") else {
        return Value::Unknown;
    };
    let class = |n: &str| -> Value {
        match names.required.get(n) {
            Some(module) => Value::Typed(format!("{REQUIRED}{module}")),
            None if names.classes.contains(n) => Value::Typed(n.to_string()),
            None => Value::Unknown,
        }
    };
    match name.kind() {
        "identifier" if text(name, src) == "setmetatable" => arguments(value)
            .get(1)
            .filter(|m| m.kind() == "identifier")
            .map_or(Value::Unknown, |m| class(text(*m, src))),
        "identifier" => class(text(name, src)),
        "dot_index_expression" | "method_index_expression" => {
            let member = name
                .child_by_field_name("field")
                .or_else(|| name.child_by_field_name("method"))
                .map_or("", |m| text(m, src));
            match name.child_by_field_name("table") {
                Some(t) if t.kind() == "identifier" && member == "new" => class(text(t, src)),
                _ => Value::Unknown,
            }
        }
        _ => Value::Unknown,
    }
}

/// The names busted gives a spec file: its groups, tests and hooks — calls
/// of none of the project's functions.
const BUSTED: &[&str] = &[
    "describe",
    "context",
    "insulate",
    "expose",
    "it",
    "pending",
    "spec",
    "test",
    "before_each",
    "after_each",
    "setup",
    "teardown",
    "lazy_setup",
    "lazy_teardown",
    "strict_setup",
    "strict_teardown",
    "finally",
];

/// The call sites of a Lua file, each attributed to the innermost
/// function, test or group of the outline around it.
pub fn calls(root: Node, src: &str, symbols: &[Located]) -> Vec<CallSite> {
    let context = context(root, src);
    let classes: HashSet<String> = context.types.iter().map(|(n, _)| n.clone()).collect();
    let names = Names::read(root, src, classes);
    // Who makes a call: the innermost of these around it.
    let callers: Vec<(usize, usize, &str)> = symbols
        .iter()
        .filter(|l| crate::projectcalls::is_node_kind(&l.symbol.kind))
        .map(|l| (l.declaration.0, l.declaration.1, l.symbol.name.as_str()))
        .collect();
    let caller_at = |at: usize| -> Option<String> {
        callers
            .iter()
            .filter(|(start, end, _)| *start <= at && at < *end)
            .min_by_key(|(start, end, _)| end - start)
            .map(|(_, _, name)| name.to_string())
    };
    let defined: HashSet<&str> = symbols
        .iter()
        .filter(|l| crate::outline::is_callable(&l.symbol.kind))
        .map(|l| l.symbol.name.as_str())
        .collect();
    let mut bound: HashMap<usize, HashMap<String, Value>> = HashMap::new();
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let children = named_children(node);
        stack.extend(children.into_iter().rev());
        if node.kind() != "function_call" {
            continue;
        }
        let Some(name) = node.child_by_field_name("name") else {
            continue;
        };
        // The functions around the call, innermost first: the names each
        // binds.
        let mut functions = Vec::new();
        let mut cur = node.parent();
        while let Some(n) = cur {
            if matches!(n.kind(), "function_declaration" | "function_definition") {
                functions.push(n);
            }
            cur = n.parent();
        }
        let local = |n: &str, bound: &mut HashMap<usize, HashMap<String, Value>>| {
            functions.iter().find_map(|f| {
                bound
                    .entry(f.id())
                    .or_insert_with(|| bound_in(*f, src, &names))
                    .get(n)
                    .cloned()
            })
        };
        let value_of = |on: Node, bound: &mut HashMap<usize, HashMap<String, Value>>| -> Value {
            match on.kind() {
                "identifier" => {
                    let n = text(on, src);
                    if let Some(v) = local(n, bound) {
                        return v;
                    }
                    if n == "self" {
                        return match functions.is_empty() {
                            true => Value::Unknown,
                            false => Value::Own,
                        };
                    }
                    if let Some(module) = names.required.get(n) {
                        return Value::Module(module.clone());
                    }
                    if LIBRARY_TABLES.contains(&n) || names.library.contains(n) {
                        return Value::Library;
                    }
                    Value::Table(n.to_string())
                }
                "dot_index_expression" => {
                    // A path of names from a table (`M.handlers`); a field
                    // of anything else is of no type read.
                    let path = text(on, src);
                    let root = path.split('.').next().unwrap_or("");
                    let plain = path
                        .chars()
                        .all(|c| c == '.' || c == '_' || c.is_alphanumeric());
                    if !plain || root == "self" || local(root, bound).is_some() {
                        return Value::Unknown;
                    }
                    if LIBRARY_TABLES.contains(&root) || names.library.contains(root) {
                        return Value::Library;
                    }
                    // `shop.store:save()` with `shop = require "shop"`: the
                    // module of that name, as a package's own `init.lua`
                    // most often names its fields (`M.store = require
                    // "shop.store"`) — else the package's.
                    if let Some(module) = names.required.get(root) {
                        let rest = &path[root.len()..];
                        return Value::Module(format!("{module}{rest}"));
                    }
                    Value::Table(path.to_string())
                }
                "function_call" => built(on, src, &names),
                _ => Value::Unknown,
            }
        };
        let site = |callee: &str,
                    method: bool,
                    receiver: Option<Receiver>,
                    qualifier: Option<String>| CallSite {
            caller: caller_at(node.start_byte()),
            callee: callee.to_string(),
            method,
            receiver,
            qualifier,
            arity: None,
            arguments: None,
            more_lists: 0,
            constant: None,
            line: line_of(node),
        };
        let through = |value: Value, callee: &str| -> Option<CallSite> {
            Some(match value {
                Value::Own => site(callee, true, Some(Receiver::Own), None),
                Value::Typed(ty) => site(callee, true, Some(Receiver::Type(ty)), None),
                Value::Module(module) => {
                    site(callee, true, None, Some(format!("{REQUIRED}{module}")))
                }
                Value::Table(path) => site(callee, true, None, Some(path)),
                Value::Unknown => site(callee, true, None, None),
                Value::Library => return None,
            })
        };
        match name.kind() {
            "identifier" => {
                let callee = text(name, src);
                if local(callee, &mut bound).is_some() || names.required.contains_key(callee) {
                    continue;
                }
                if let Some((table, field)) = names.aliases.get(callee) {
                    let value = match names.required.get(table) {
                        Some(module) => Value::Module(module.clone()),
                        None if LIBRARY_TABLES.contains(&table.as_str())
                            || names.library.contains(table) =>
                        {
                            Value::Library
                        }
                        None => Value::Table(table.clone()),
                    };
                    out.extend(through(value, field));
                    continue;
                }
                // (busted's names are its unless the file has a function
                // of the name: `local function describe(x)`.)
                let busted = BUSTED.contains(&callee) && !defined.contains(callee);
                if BUILTINS.contains(&callee) || busted {
                    continue;
                }
                out.push(site(callee, false, None, None));
            }
            "dot_index_expression" | "method_index_expression" => {
                let (Some(on), Some(member)) = (
                    name.child_by_field_name("table"),
                    name.child_by_field_name("field")
                        .or_else(|| name.child_by_field_name("method")),
                ) else {
                    continue;
                };
                // (busted's `describe.only(…)`, `it.skip`.)
                if on.kind() == "identifier"
                    && BUSTED.contains(&text(on, src))
                    && local(text(on, src), &mut bound).is_none()
                {
                    continue;
                }
                let value = value_of(on, &mut bound);
                out.extend(through(value, text(member, src)));
            }
            _ => {}
        }
    }
    out
}

/// Most lines one doc comment runs over.
const MAX_DOC_LINES: usize = 400;

/// The tags that say where a doc belongs, not what the code does: LDoc's
/// `@module`, `@classmod`, `@function`, `@local`; LuaLS's `@class`,
/// `@meta`, `@diagnostic`.
const PLACING_TAGS: &[&str] = &[
    "module",
    "classmod",
    "submodule",
    "script",
    "function",
    "lfunction",
    "local",
    "within",
    "section",
    "pragma",
    "export",
    "class",
    "meta",
    "diagnostic",
    "type",
    "alias",
    "cast",
];

/// The first word of `text` as a type is written — brackets, parentheses
/// and angle brackets held together (`table<string, integer>`,
/// `fun(a: integer): string`) — and the rest.
fn type_word(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    let mut depth = 0usize;
    for (i, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => depth = depth.saturating_sub(1),
            c if c.is_whitespace() && depth == 0 => {
                // (`fun(): integer`: a function type's result follows a
                // colon and a space.)
                if text[..i].ends_with(':') {
                    continue;
                }
                return (&text[..i], text[i..].trim_start());
            }
            _ => {}
        }
    }
    (text, "")
}

/// A LuaLS annotation (`@param name type text`, what follows `---`) as
/// JSDoc writes it (`@param {type} name text`); `None` for one that says
/// where the doc belongs ([`PLACING_TAGS`]).
fn luals_line(tag_line: &str) -> Option<String> {
    let (tag, rest) = tag_line
        .split_once(char::is_whitespace)
        .unwrap_or((tag_line, ""));
    let rest = rest.trim();
    // (A `# text` after a type is the text.)
    let described = |s: &str| s.trim_start().trim_start_matches('#').trim().to_string();
    Some(match tag {
        "param" => {
            let (name, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let (ty, text) = type_word(rest);
            let name = match name.strip_suffix('?') {
                Some(n) => format!("[{n}]"),
                None => name.to_string(),
            };
            format!("@param {{{ty}}} {name} {}", described(text))
        }
        "return" => {
            let (ty, text) = type_word(rest);
            format!("@returns {{{ty}}} {}", described(text))
        }
        "field" => {
            let rest = ["public ", "private ", "protected ", "package "]
                .iter()
                .find_map(|p| rest.strip_prefix(p))
                .unwrap_or(rest);
            let (name, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let (ty, text) = type_word(rest);
            format!(
                "@property {{{ty}}} {} {}",
                name.trim_end_matches('?'),
                described(text)
            )
        }
        t if PLACING_TAGS.contains(&t) => return None,
        _ => format!("@{tag_line}"),
    })
}

/// An LDoc tag (`@param name text`, what follows `-- `) as JSDoc writes
/// it: `@tparam type name` as `@param {type} name`, `@param[opt]` as
/// optional, `@treturn` and `@return` as `@returns`, `@usage` as an
/// example, `@raise` as `@throws`; `None` for one that says where the doc
/// belongs.
fn ldoc_line(tag_line: &str) -> Option<String> {
    let (head, rest) = tag_line
        .split_once(char::is_whitespace)
        .unwrap_or((tag_line, ""));
    let rest = rest.trim();
    // `@param[opt]`, `@param[type=string]`.
    let (tag, modifiers) = match head.split_once('[') {
        Some((tag, m)) => (tag, m.trim_end_matches(']')),
        None => (head, ""),
    };
    let optional = modifiers.split(',').any(|m| m.trim() == "opt");
    let typed = modifiers
        .split(',')
        .find_map(|m| m.trim().strip_prefix("type="));
    let named = |name: &str| match optional {
        true => format!("[{name}]"),
        false => name.to_string(),
    };
    Some(match tag {
        "param" => {
            let (name, text) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            match typed {
                Some(ty) => format!("@param {{{ty}}} {} {}", named(name), text.trim()),
                None => format!("@param {} {}", named(name), text.trim()),
            }
        }
        "tparam" => {
            let (ty, rest) = type_word(rest);
            let (name, text) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            format!("@param {{{ty}}} {} {}", named(name), text.trim())
        }
        "return" => match typed {
            Some(ty) => format!("@returns {{{ty}}} {rest}"),
            None => format!("@returns {rest}"),
        },
        "treturn" => {
            let (ty, text) = type_word(rest);
            format!("@returns {{{ty}}} {text}")
        }
        "usage" => format!("@example {rest}"),
        "raise" => format!("@throws {rest}"),
        "field" => format!("@property {rest}"),
        t if PLACING_TAGS.contains(&t) => return None,
        _ => format!("@{tag_line}"),
    })
}

/// A doc's lines with their comment marks gone and their tags read as
/// JSDoc's: `---@…` as LuaLS writes them, `-- @…` as LDoc does.
fn doc_text(lines: &[&str]) -> Option<String> {
    let mut out: Vec<String> = Vec::new();
    for line in lines {
        let t = line.trim();
        // A rule of dashes (`-------`) frames a doc; it says nothing.
        if t.chars().all(|c| c == '-') {
            continue;
        }
        if let Some(tag) = t.strip_prefix("---@") {
            out.extend(luals_line(tag.trim_end()));
            continue;
        }
        let body = t.trim_start_matches('-');
        let body = body.strip_prefix(' ').unwrap_or(body);
        match body.trim_start().strip_prefix('@') {
            Some(tag) if tag.starts_with(|c: char| c.is_ascii_alphabetic()) => {
                out.extend(ldoc_line(tag.trim_end()));
            }
            _ => out.push(body.trim_end().to_string()),
        }
    }
    let text = out.join("\n").trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// The long comment (`--[[ … ]]`, `--[==[ … ]==]`) ending on line `end`:
/// its first line and its text.
fn long_comment(lines: &[&str], end: usize) -> Option<(usize, String)> {
    let last = lines[end].trim_end();
    let level = last
        .strip_suffix(']')?
        .chars()
        .rev()
        .take_while(|c| *c == '=')
        .count();
    let close = format!("]{}]", "=".repeat(level));
    let open = format!("--[{}[", "=".repeat(level));
    let first = (end.saturating_sub(MAX_DOC_LINES)..=end)
        .rev()
        .find(|&i| lines[i].trim_start().starts_with(&open))?;
    let text = lines[first..=end].join("\n");
    let inner = text.trim().strip_prefix(&open)?;
    let inner = inner.strip_suffix(&close)?;
    Some((first, inner.to_string()))
}

/// The doc on the lines ending at `end` (0-based) above a declaration: the
/// run of `--` comment lines there — LDoc's (`--- Summary.` then `-- @param
/// name text`), LuaLS's annotations (`---@param name type text`) and plain
/// comments alike — or a long comment, its tags read as JSDoc's.
pub fn doc_above(lines: &[&str], end: usize) -> Option<String> {
    let last = lines.get(end)?.trim();
    if !last.starts_with("--") {
        // (A long comment's closing line need not start with `--`.)
        let (_, inner) = long_comment(lines, end)?;
        return doc_text(&inner.lines().collect::<Vec<_>>());
    }
    if last.starts_with("--[") && last.ends_with(']') {
        let (_, inner) = long_comment(lines, end)?;
        return doc_text(&inner.lines().collect::<Vec<_>>());
    }
    let first = (end.saturating_sub(MAX_DOC_LINES)..=end)
        .rev()
        .take_while(|&i| {
            let t = lines[i].trim_start();
            t.starts_with("--") && !t.starts_with("--[[") && !t.starts_with("--[=")
        })
        .last()?;
    // (A shebang's line is no doc's.)
    doc_text(&lines[first..=end])
}

/// A Lua file's own doc: the comment at its top (past a `#!` line) when it
/// is a doc — LDoc's `---` block, or one naming the file's `@module`,
/// `@classmod` or `@script` — its tags but its text and examples left out.
pub fn module_doc(source: &str) -> String {
    let lines: Vec<&str> = source.lines().collect();
    let mut at = 0;
    if lines.first().is_some_and(|l| l.starts_with("#!")) {
        at = 1;
    }
    while lines.get(at).is_some_and(|l| l.trim().is_empty()) {
        at += 1;
    }
    let Some(first) = lines.get(at).map(|l| l.trim_start()) else {
        return String::new();
    };
    let block: Vec<&str> = if first.starts_with("--[") {
        let Some(end) = (at..lines.len().min(at + MAX_DOC_LINES)).find(|&i| {
            lines[i].trim_end().ends_with(']')
                && long_comment(&lines, i).is_some_and(|(f, _)| f == at)
        }) else {
            return String::new();
        };
        lines[at..=end].to_vec()
    } else {
        lines[at..]
            .iter()
            .take_while(|l| l.trim_start().starts_with("--"))
            .copied()
            .collect()
    };
    let whole = block.join("\n");
    let names_file = ["@module", "@classmod", "@script", "@submodule"]
        .iter()
        .any(|t| whole.contains(t));
    if !(first.starts_with("---") || names_file) {
        return String::new();
    }
    let text = match first.starts_with("--[") {
        true => long_comment(&lines, at + block.len() - 1)
            .map(|(_, inner)| inner)
            .unwrap_or_default(),
        false => whole,
    };
    let doc = doc_text(&text.lines().collect::<Vec<_>>()).unwrap_or_default();
    doc.lines()
        .take_while(|l| !l.trim_start().starts_with('@'))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// The patterns that mark a risk in Lua code ([`crate::weakspots`]): a
/// shell command run, and the `debug` library bending the language — a
/// type's metatable set, a hook on every call or line, a function's
/// upvalues or a caller's locals written from outside. `load` and its
/// kin are counted apart ([`computed_loads`]). `rawset` and `rawget` are
/// left out: libraries use them to skip their own `__index` and
/// `__newindex`, as they are meant to be.
pub const RISKS: &[(&str, crate::weakspots::Risk)] = &[
    ("os.execute(", crate::weakspots::Risk::Shell),
    ("io.popen(", crate::weakspots::Risk::Shell),
    ("debug.setmetatable(", crate::weakspots::Risk::Unsafe),
    ("debug.sethook(", crate::weakspots::Risk::Unsafe),
    ("debug.setupvalue(", crate::weakspots::Risk::Unsafe),
    ("debug.upvaluejoin(", crate::weakspots::Risk::Unsafe),
    ("debug.setlocal(", crate::weakspots::Risk::Unsafe),
    ("setfenv(", crate::weakspots::Risk::Unsafe),
];

/// How many `and`s and `or`s a function's code holds: each one more way
/// through it ([`crate::weakspots`]).
pub fn short_circuits(function: Node) -> usize {
    let mut n = 0;
    let mut stack = vec![function];
    while let Some(node) = stack.pop() {
        if node.kind() == "binary_expression"
            && node
                .child_by_field_name("operator")
                .is_some_and(|op| matches!(op.kind(), "and" | "or"))
        {
            n += 1;
        }
        stack.extend(named_children(node));
    }
    n
}

/// How many times `code` (a function's text, its strings and comments
/// blanked) runs text it computed as code: `load`, `loadstring`, `dofile`
/// or `loadfile` of anything but a literal — a string blanked leaves only
/// spaces between the parentheses, and a `require` of a module names one.
pub fn computed_loads(code: &str) -> usize {
    let is_name = |c: char| c == '_' || c == '.' || c == ':' || c.is_alphanumeric();
    ["load(", "loadstring(", "dofile(", "loadfile("]
        .iter()
        .map(|call| {
            code.match_indices(call)
                .filter(|(at, _)| !code[..*at].ends_with(is_name))
                .filter(|(at, _)| {
                    let args = &code[at + call.len()..];
                    let first = args.trim_start();
                    // (`load(  )` of a literal, or of nothing.)
                    !(first.starts_with(')') || first.starts_with(','))
                })
                .count()
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::{self, Lang};

    const FIXTURE: &str = include_str!("../tests/fixtures/langs/a.lua");

    fn tree(src: &str) -> tree_sitter::Tree {
        highlight::parse(src, Lang::Lua).expect("parses")
    }

    #[test]
    fn queries_compile() {
        let lang: tree_sitter::Language = tree_sitter_lua::LANGUAGE.into();
        for (name, q) in [
            ("highlights", HIGHLIGHTS),
            ("tags", TAGS),
            ("imports", IMPORT_QUERY),
        ] {
            if let Err(e) = tree_sitter::Query::new(&lang, q) {
                panic!("{name}: {e}");
            }
        }
    }

    /// Reads every Lua file under `LUA_SWEEP_DIR` and says what the
    /// grammar could not read, and what each file's outline, calls and
    /// imports came to.
    /// `LUA_SWEEP_DIR=<folder> cargo test -p clew-core --lib sweep_real_lua
    /// -- --ignored --nocapture`
    #[test]
    #[ignore = "reads a folder of real Lua named by LUA_SWEEP_DIR"]
    fn sweep_real_lua() {
        let Ok(dir) = std::env::var("LUA_SWEEP_DIR") else {
            return;
        };
        let mut files = Vec::new();
        let mut stack = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if highlight::detect(&path) == Some("lua") {
                    files.push(path);
                }
            }
        }
        files.sort();
        let (mut clean, mut symbols, mut sites, mut loads) = (0, 0, 0, 0);
        let mut slowest = (std::time::Duration::ZERO, String::new());
        for path in &files {
            let Ok(text) = std::fs::read_to_string(path) else {
                continue;
            };
            let started = std::time::Instant::now();
            let t = tree(&text);
            let located = crate::outline::extract_located(&text, "lua");
            sites += calls(t.root_node(), &text, &located).len();
            loads += imports(t.root_node(), &text).len();
            symbols += located.len();
            let took = started.elapsed();
            if took > slowest.0 {
                slowest = (took, path.display().to_string());
            }
            if !t.root_node().has_error() {
                clean += 1;
                continue;
            }
            let mut errors = Vec::new();
            let mut stack = vec![t.root_node()];
            while let Some(node) = stack.pop() {
                if node.is_error() || node.is_missing() {
                    errors.push(node.start_position().row + 1);
                } else if node.has_error() {
                    stack.extend(named_children(node));
                    let mut cursor = node.walk();
                    stack.extend(node.children(&mut cursor).filter(|c| !c.is_named()));
                }
            }
            errors.sort();
            println!("{} — errors at lines {errors:?}", path.display());
        }
        println!(
            "{clean} of {} files read whole; {symbols} symbols, {sites} calls, {loads} imports; slowest {:?} {}",
            files.len(),
            slowest.0,
            slowest.1
        );
    }

    /// What a file loads: `require` with or without parentheses, through
    /// `pcall` or `xpcall`, through `_G`; `dofile` and `loadfile` by their
    /// file. A computed name is none.
    #[test]
    fn imports_are_requires_and_files_loaded() {
        let src = "local a = require(\"a.b\")\nlocal c = require 'c'\nlocal d = require [[d]]\nlocal ok, e = pcall(require, \"e\")\nlocal ok2, f = xpcall(require, debug.traceback, 'f.g')\nlocal ok3, h = _G.pcall(_G.require, 'h')\ndofile(\"conf/x.lua\")\nlocal y = loadfile 'y.lua'\nlocal z = require(name)\nlocal w = require(\"w\\n\")\n";
        let t = tree(src);
        let got: Vec<(String, usize)> = imports(t.root_node(), src)
            .into_iter()
            .map(|r| (r.module, r.line))
            .collect();
        let want: Vec<(String, usize)> = [
            ("a.b", 1),
            ("c", 2),
            ("d", 3),
            ("e", 4),
            ("f.g", 5),
            ("h", 6),
            ("file:conf/x.lua", 7),
            ("file:y.lua", 8),
        ]
        .iter()
        .map(|(m, l)| (m.to_string(), *l))
        .collect();
        assert_eq!(got, want);
        assert_eq!(statement("a.b"), "require \"a.b\"");
        assert_eq!(statement("file:conf/x.lua"), "dofile \"conf/x.lua\"");
        assert_eq!(module_files("a.b"), ["a/b.lua", "a/b/init.lua"]);
    }

    /// What a call is made through: a required module (and a module named
    /// through its field), a local alias of a module's function, `self`, a
    /// value a class's constructor built, a table by its path; nothing of
    /// the standard library's, nor a builtin, nor busted's own, nor a
    /// parameter's or a local function value's.
    #[test]
    fn calls_say_what_they_are_made_through() {
        let src = "\
local shop = require(\"shop\")
local Cart = require(\"shop.cart\")
local insert = table.insert
local round = shop.round
local Item = {}
Item.__index = Item
function Item:total(f)
  f(1)
  local g = function() end
  g()
  insert({}, 1)
  print(self:base())
  local c = Cart.new()
  c:add(Item.new())
  shop.store.save()
  return round(string.len(\"x\"))
end
describe(\"x\", function() it(\"y\", function() Item.total() end) end)
";
        let t = tree(src);
        let located = crate::outline::extract_located(src, "lua");
        let got: Vec<String> = calls(t.root_node(), src, &located)
            .into_iter()
            .map(|c| {
                format!(
                    "{}>{} {:?} {}",
                    c.caller.unwrap_or_default(),
                    c.callee,
                    c.receiver,
                    c.qualifier.unwrap_or_default()
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                "total>base Some(Own) ",
                "total>new None require:shop.cart",
                "total>add Some(Type(\"require:shop.cart\")) ",
                "total>new None Item",
                "total>save None require:shop.store",
                "total>round None require:shop",
                "y>total None Item",
            ]
        );
    }

    /// LuaLS's annotations and LDoc's tags, as JSDoc writes them; the tags
    /// that only place a doc, left out.
    #[test]
    fn doc_tags_read_as_jsdoc() {
        assert_eq!(
            luals_line("param opts? table<string, integer> # The options."),
            Some("@param {table<string, integer>} [opts] The options.".into())
        );
        assert_eq!(
            luals_line("return fun(a: integer): string cb"),
            Some("@returns {fun(a: integer): string} cb".into())
        );
        assert_eq!(
            luals_line("field private count integer"),
            Some("@property {integer} count ".into())
        );
        assert_eq!(luals_line("class Food : Item"), None);
        assert_eq!(
            ldoc_line("param[opt] b the second"),
            Some("@param [b] the second".into())
        );
        assert_eq!(
            ldoc_line("tparam {string,...} names the names"),
            Some("@param {{string,...}} names the names".into())
        );
        assert_eq!(ldoc_line("usage f(1)"), Some("@example f(1)".into()));
        assert_eq!(ldoc_line("classmod pl.Map"), None);
        let doc = doc_above(&["--[[", "  A long doc.", "  @return the sum", "]]"], 3).unwrap();
        assert_eq!(doc, "A long doc.\n@returns the sum");
        assert_eq!(
            module_doc(FIXTURE),
            "A small shop: items, a cart and its checkout."
        );
        assert_eq!(module_doc("-- just a note\nlocal x = 1\n"), "");
        assert_eq!(
            module_doc("--[[--\nA module.\n@module m\n]]\nreturn {}\n"),
            "A module."
        );
    }

    /// The classes a file makes, and their bases, however it makes them.
    #[test]
    fn classes_and_their_bases() {
        let src = "\
local class = require 'middleclass'
local A = class('A')
local B = class('B', A)
local C = A:subclass('C')
local D = Base:extend()
local E = class(A)
class.F(B)
class(A, nil, G)
H = setmetatable({}, { __index = A })
local I = {}
I.__index = I
---@class J : A, B
---@class (exact) K
--- @classmod not.a.class
-- @class function
function make()
  local inst = setmetatable({}, I)
  return inst
end
return A
";
        let t = tree(src);
        let got = context(t.root_node(), src);
        let names: Vec<(&str, Vec<&str>)> = got
            .types
            .iter()
            .map(|(n, b)| (n.as_str(), b.iter().map(String::as_str).collect()))
            .collect();
        assert_eq!(
            names,
            [
                ("A", vec![]),
                ("B", vec!["A"]),
                ("C", vec!["A"]),
                ("D", vec!["Base"]),
                ("E", vec!["A"]),
                ("F", vec!["B"]),
                ("G", vec!["A"]),
                ("H", vec!["A"]),
                ("I", vec![]),
                ("J", vec!["A", "B"]),
                ("K", vec![]),
            ]
        );
        assert_eq!(got.returns, ["A"]);
    }

    /// A busted spec's groups and tests are in its outline by their titles,
    /// the functions inside them their own; a call of no maker is no class.
    #[test]
    fn a_spec_is_outlined_by_its_titles() {
        let src = "local utils = require('x')\nlocal made = utils.make()\ndescribe(\"Cart\", function()\n  local function helper() end\n  it(\"adds\", function() helper() end)\n  pending(\"empties\")\nend)\n";
        let got: Vec<(String, String, usize)> = crate::outline::extract(src, "lua")
            .into_iter()
            .map(|s| (s.kind, s.name, s.line))
            .collect();
        let want: Vec<(String, String, usize)> = [
            ("suite", "Cart", 3),
            ("function", "helper", 4),
            ("test", "adds", 5),
            ("test", "empties", 6),
        ]
        .iter()
        .map(|(k, n, l)| (k.to_string(), n.to_string(), *l))
        .collect();
        assert_eq!(got, want);
    }

    /// busted's filter is a Lua pattern of the full name, its magic
    /// characters escaped; text loaded as code is counted where it is no
    /// literal.
    #[test]
    fn filters_and_loads() {
        assert_eq!(
            busted_filter(&["a.b".into(), "c (d)".into()], false),
            "^a%.b c %(d%)$"
        );
        assert_eq!(busted_filter(&["Cart".into()], true), "^Cart ");
        assert_eq!(
            computed_loads("load(code) load(     ) myload(x) x.load(y) dofile(p)"),
            2
        );
    }
}
