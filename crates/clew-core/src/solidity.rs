//! Solidity as Clew reads it: its highlighting and outline queries, its
//! NatSpec docs and what of it is API, its imports, and the graph's view of
//! it — who calls what, read off the tree, and what each file says of its
//! contracts, their state and what they inherit.
//!
//! A contract is a class: `contract Vault is Owned, IVault` inherits as
//! Java's classes do (in C3 order, which `super` follows), `this.f()` and a
//! bare `f()` are the contract's own, `v.f()` is the type `v` is declared
//! as. What is Solidity's own: a modifier named on a function runs as a
//! call of it; `using L for T` makes `x.f()` on a `T` the library `L`'s
//! `f(x)`; `new C(…)` and a base named with its arguments run a
//! constructor; `emit E(…)` and `revert E(…)` name an event and an error,
//! which are no functions.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use crate::outline::Located;
use crate::projectcalls::{CallSite, RETURNED, Receiver, SUPER, THROUGH};

/// The name a constructor has in the outline, as Solidity writes it: `new
/// Vault(…)` and a base's arguments (`is Owned(msg.sender)`) call it.
pub const CONSTRUCTOR: &str = "constructor";

/// Solidity's highlights, for tree-sitter-solidity. The crate's own query
/// names captures Clew draws no style for (`@repeat`, `@include`,
/// `@conditional`) and calls every type's name and every member call a
/// plain `@type` or `@function`: this one is written for Clew's names.
/// Later patterns win (see `highlight::Lang::highlight_parts`).
pub const HIGHLIGHTS: &str = r#"
(identifier) @variable
(yul_identifier) @variable

[
  "pragma" "import" "from" "as" "contract" "abstract" "interface" "library"
  "is" "struct" "enum" "event" "error" "using" "for" "global" "type"
  "constant" "assembly" "emit" "revert" "public" "internal" "private"
  "external" "pure" "view" "payable" "modifier" "constructor" "receive"
  "fallback" "memory" "storage" "calldata" "transient" "function" "returns"
  "return" "if" "else" "while" "do" "break" "continue" "try" "catch" "new"
  "delete" "override" "anonymous" "indexed" "let" "switch" "case" "default"
  "layout" "at" "var"
] @keyword
[(virtual) (immutable) (unchecked) (yul_leave) (yul_break) (yul_continue)] @keyword
(number_unit) @keyword

[
  "=" "+=" "-=" "*=" "/=" "%=" "|=" "&=" "^=" "<<=" ">>=" ":=" "&&" "||"
  "==" "!=" "<" "<=" ">" ">=" "+" "-" "*" "/" "%" "**" "&" "|" "^" "~" "<<"
  ">>" "!" "++" "--" "=>" "->" "?"
] @operator
(solidity_version_comparison_operator) @operator

["(" ")" "[" "]" "{" "}"] @punctuation.bracket
["," "." ";" ":"] @punctuation.delimiter

(primitive_type) @type.builtin
"mapping" @type.builtin
(user_defined_type (identifier) @type)
(contract_declaration name: (identifier) @type)
(interface_declaration name: (identifier) @type)
(library_declaration name: (identifier) @type)
(struct_declaration name: (identifier) @type)
(enum_declaration name: (identifier) @type)
(event_definition name: (identifier) @type)
(error_declaration name: (identifier) @type)
(user_defined_type_definition name: (identifier) @type)
(emit_statement name: (expression (identifier) @type))
(revert_statement error: (expression (identifier) @type))
(struct_expression type: (expression (identifier) @type))
(meta_type_expression "type" @keyword)

(import_directive import_name: (identifier) @type)
(import_directive alias: (identifier) @module)

(function_definition name: (identifier) @function.definition)
(modifier_definition name: (identifier) @function.definition)
(yul_function_definition . (yul_identifier) @function.definition)

(parameter name: (identifier) @variable.parameter)
(event_parameter name: (identifier) @variable.parameter)
(error_parameter name: (identifier) @variable.parameter)
(struct_member name: (identifier) @property)
(state_variable_declaration name: (identifier) @property)
(state_variable_declaration "constant" name: (identifier) @constant)
(constant_variable_declaration name: (identifier) @constant)
(enum_value) @constant
(member_expression property: (identifier) @property)
(struct_field_assignment name: (identifier) @property)
(call_struct_argument name: (identifier) @property)

((identifier) @variable.builtin
  (#any-of? @variable.builtin "this" "super" "msg" "block" "tx" "abi"))

(modifier_invocation (identifier) @function)
(call_expression function: (expression (identifier) @function))
(call_expression function: (expression (member_expression property: (identifier) @function.method)))
(call_expression function: (expression (struct_expression type: (expression (identifier) @function))))
(call_expression
  function: (expression (struct_expression
    type: (expression (member_expression property: (identifier) @function.method)))))
((call_expression function: (expression (identifier) @function.builtin))
  (#any-of? @function.builtin
    "require" "assert" "keccak256" "sha256" "ripemd160" "ecrecover" "addmod"
    "mulmod" "blockhash" "blobhash" "gasleft" "selfdestruct"))
(payable_conversion_expression "payable" @function.builtin)
(yul_evm_builtin) @function.builtin
(yul_function_call function: (yul_identifier) @function)

[(true) (false) (yul_boolean)] @constant.builtin
[(number_literal) (yul_decimal_number) (yul_hex_number)] @number
(solidity_version) @number
[(string) (hex_string_literal) (unicode_string_literal) (yul_string_literal) (yul_hex_string_literal)] @string

(comment) @comment
"#;

/// The Solidity outline: contracts (an abstract one too) and interfaces,
/// libraries (a module of functions, called through its name or bound to
/// a type by `using`), structs and their members, enums and their values,
/// events, errors, value types (`type Shares is uint256`), state variables
/// (a `constant` one a constant, `outline::refine_kind`) and file-level
/// constants; a contract's functions, modifiers, constructor and
/// `receive`/`fallback` as its methods, a file's own functions as
/// functions.
pub const TAGS: &str = r#"
(contract_declaration name: (identifier) @name) @definition.class
(interface_declaration name: (identifier) @name) @definition.interface
(library_declaration name: (identifier) @name) @definition.module
(struct_declaration name: (identifier) @name) @definition.struct
(struct_member name: (identifier) @name) @definition.field
(enum_declaration name: (identifier) @name) @definition.enum
(enum_body (enum_value) @name @definition.constant)
(event_definition name: (identifier) @name) @definition.event
(error_declaration name: (identifier) @name) @definition.error
(user_defined_type_definition name: (identifier) @name) @definition.type
(constant_variable_declaration name: (identifier) @name) @definition.constant
(state_variable_declaration name: (identifier) @name) @definition.field
(contract_body (function_definition name: (identifier) @name) @definition.method)
(source_file (function_definition name: (identifier) @name) @definition.function)
(modifier_definition name: (identifier) @name) @definition.method
(constructor_definition "constructor" @name) @definition.method
(fallback_receive_definition ["receive" "fallback"] @name) @definition.method
"#;

fn text<'a>(node: Node, src: &'a str) -> &'a str {
    src.get(node.byte_range()).unwrap_or("")
}

/// What declares a callable: a function (a contract's, an interface's, a
/// library's or the file's own), a modifier, a constructor, `receive` and
/// `fallback`.
pub const FN_KINDS: &[&str] = &[
    "function_definition",
    "modifier_definition",
    "constructor_definition",
    "fallback_receive_definition",
];

/// What declares a type with members of its own.
const CONTAINER_KINDS: &[&str] = &[
    "contract_declaration",
    "interface_declaration",
    "library_declaration",
];

/// The names a function body reads that are the chain's, never a value of
/// the project's: `msg.sender`, `block.timestamp`, `abi.encode(…)`.
const GLOBALS: &[&str] = &["msg", "block", "tx", "abi", "now"];

/// The functions Solidity itself gives, called bare: never a project's.
const BUILTINS: &[&str] = &[
    "require",
    "assert",
    "revert",
    "keccak256",
    "sha256",
    "sha3",
    "ripemd160",
    "ecrecover",
    "addmod",
    "mulmod",
    "blockhash",
    "blobhash",
    "gasleft",
    "selfdestruct",
    "suicide",
];

/// The name a callable declaration has in the outline: a function's or a
/// modifier's own, [`CONSTRUCTOR`], `receive` or `fallback` (an old
/// unnamed `function() external` is the fallback).
fn callable_name(decl: Node, src: &str) -> Option<String> {
    match decl.kind() {
        "function_definition" | "modifier_definition" => decl
            .child_by_field_name("name")
            .map(|n| text(n, src).to_string()),
        "constructor_definition" => Some(CONSTRUCTOR.to_string()),
        "fallback_receive_definition" => {
            let mut cursor = decl.walk();
            let receive = decl.children(&mut cursor).any(|c| c.kind() == "receive");
            Some(if receive { "receive" } else { "fallback" }.to_string())
        }
        _ => None,
    }
}

/// The contract, interface or library around `node`.
fn container_of(node: Node) -> Option<Node> {
    let mut cur = node.parent();
    while let Some(n) = cur {
        if CONTAINER_KINDS.contains(&n.kind()) {
            return Some(n);
        }
        cur = n.parent();
    }
    None
}

fn name_of(decl: Node, src: &str) -> Option<String> {
    decl.child_by_field_name("name")
        .map(|n| text(n, src).to_string())
}

/// What a definition at `node` (any node inside its declaration) belongs
/// to: the contract, interface or library it is declared in. A file's own
/// function belongs to none.
pub fn owner_of(node: Node, src: &str) -> Option<String> {
    let mut cur = Some(node);
    while let Some(n) = cur {
        if FN_KINDS.contains(&n.kind()) {
            return container_of(n).and_then(|c| name_of(c, src));
        }
        cur = n.parent();
    }
    None
}

/// A primitive type by the one name Solidity gives it: `uint` is
/// `uint256`, `int` `int256`, `byte` `bytes1`, an `address payable` an
/// `address`.
fn primitive(written: &str) -> String {
    let words: Vec<&str> = written.split_whitespace().collect();
    match words.first().copied().unwrap_or("") {
        "uint" => "uint256".into(),
        "int" => "int256".into(),
        "byte" => "bytes1".into(),
        "ufixed" => "ufixed128x18".into(),
        "fixed" => "fixed128x18".into(),
        word => word.to_string(),
    }
}

/// Whether a type (as [`type_of`] writes it) is one of Solidity's own —
/// a primitive, an array or a mapping (`[]…`) — whose members no project
/// declares, a library bound to it by `using` aside.
fn builtin_type(ty: &str) -> bool {
    ty.starts_with("[]")
        || ty == "function"
        || matches!(
            ty,
            "address" | "bool" | "string" | "bytes" | "var" | "fixed" | "ufixed"
        )
        || ty.starts_with("uint")
        || ty.starts_with("int")
        || ty.starts_with("bytes")
        || ty.starts_with("fixed")
        || ty.starts_with("ufixed")
}

/// A type as the graph names it: a contract's, a struct's, an enum's by its
/// last name (`Entry` of `Ledger.Entry`), the file's own name for one it
/// imports by another (`Math` of `M` with `import {Math as M}`); a
/// primitive by its one name ([`primitive`]); an element of an array, and
/// a mapping's value, after `[]` (`[]Entry` of `Entry[]`, `[]uint256` of
/// `mapping(address => uint256)`), as an index reads them.
fn type_of(ty: Node, src: &str, aliases: &HashMap<String, String>) -> Option<String> {
    match ty.kind() {
        "primitive_type" => Some(primitive(text(ty, src))),
        "user_defined_type" => {
            let mut cursor = ty.walk();
            let last = ty
                .named_children(&mut cursor)
                .filter(|c| c.kind() == "identifier")
                .last()?;
            let name = text(last, src);
            Some(
                aliases
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| name.to_string()),
            )
        }
        "type_name" => {
            if let Some(value) = ty.child_by_field_name("value_type") {
                return type_of(value, src, aliases).map(|v| format!("[]{v}"));
            }
            let mut cursor = ty.walk();
            let children: Vec<Node> = ty.children(&mut cursor).collect();
            if children.first().is_some_and(|c| c.kind() == "function") {
                return Some("function".into());
            }
            let inner = children.iter().find(|c| c.is_named())?;
            let inner = type_of(*inner, src, aliases)?;
            // (An array's `[ … ]` after its element's type.)
            Some(match children.iter().any(|c| c.kind() == "[") {
                true => format!("[]{inner}"),
                false => inner,
            })
        }
        _ => None,
    }
}

/// The names a file gives others' declarations by its imports: `M` for
/// `Math` in `import {Math as M} from "…"`. (`import * as X` and `import
/// "…" as X` name a file: `X.Vault` is the file's `Vault`.)
fn import_aliases(root: Node, src: &str) -> (HashMap<String, String>, HashSet<String>) {
    let mut aliases = HashMap::new();
    let mut files = HashSet::new();
    let mut cursor = root.walk();
    for import in root
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "import_directive")
    {
        let mut c = import.walk();
        let children: Vec<(Option<&str>, Node)> = import
            .children(&mut c)
            .enumerate()
            .map(|(i, n)| (import.field_name_for_child(i as u32), n))
            .collect();
        let mut last_name: Option<&str> = None;
        for (field, node) in children {
            match field {
                Some("import_name") => last_name = Some(text(node, src)),
                Some("alias") => match last_name.take() {
                    Some(name) => {
                        aliases.insert(text(node, src).to_string(), name.to_string());
                    }
                    None => {
                        files.insert(text(node, src).to_string());
                    }
                },
                _ => {}
            }
        }
    }
    (aliases, files)
}

/// What a file says for the graph, beyond its calls.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Context {
    /// Each state variable's type, by its contract, and each struct
    /// member's, by its struct ([`type_of`]): what a value read through one
    /// is, in a chain of fields ([`THROUGH`]).
    pub fields: Vec<(String, String, String)>,
    /// What each callable returns, by its definition line, where it returns
    /// one value.
    pub returns: Vec<(usize, String)>,
    /// Each value type with the type it wraps (`Shares` and `uint256` for
    /// `type Shares is uint256`).
    pub aliases: Vec<(String, String)>,
    /// How many parameters each callable takes, by its definition line
    /// (twice: the fewest and the most, which Solidity has no defaults to
    /// part): which of a name's overloads a call is.
    pub arities: Vec<(usize, u8, u8)>,
}

/// Read what `src` says for the graph ([`Context`]).
pub fn context(src: &str, symbols: &[Located]) -> Context {
    let Some(tree) = crate::highlight::parse(src, crate::highlight::Lang::Solidity) else {
        return Context::default();
    };
    let root = tree.root_node();
    let (aliases, _) = import_aliases(root, src);
    let mut out = Context::default();
    let lines: HashSet<usize> = symbols
        .iter()
        .filter(|l| crate::outline::is_callable(&l.symbol.kind))
        .map(|l| l.symbol.line)
        .collect();
    out.fields = context_fields(root, src, &aliases);
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "user_defined_type_definition" => {
                let mut cursor = node.walk();
                let wraps = node
                    .named_children(&mut cursor)
                    .find(|c| c.kind() == "primitive_type");
                if let (Some(name), Some(wraps)) = (name_of(node, src), wraps) {
                    out.aliases.push((name, primitive(text(wraps, src))));
                }
            }
            kind if FN_KINDS.contains(&kind) => {
                let line = node.start_position().row + 1;
                if lines.contains(&line)
                    && let Some(ty) = returned(node, src, &aliases)
                {
                    out.returns.push((line, ty));
                }
                let mut cursor = node.walk();
                let takes = node
                    .named_children(&mut cursor)
                    .filter(|c| c.kind() == "parameter")
                    .count();
                if lines.contains(&line)
                    && kind != "modifier_definition"
                    && let Ok(n) = u8::try_from(takes)
                {
                    out.arities.push((line, n, n));
                }
                continue;
            }
            _ => {}
        }
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        stack.extend(children.into_iter().rev());
    }
    out
}

/// What a callable returns, where it returns one value: `returns (Vault)`.
fn returned(decl: Node, src: &str, aliases: &HashMap<String, String>) -> Option<String> {
    let returns = decl.child_by_field_name("return_type")?;
    let mut cursor = returns.walk();
    let mut params = returns
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "parameter");
    let only = params.next()?;
    if params.next().is_some() {
        return None;
    }
    type_of(only.child_by_field_name("type")?, src, aliases)
}

/// The bases a contract or an interface names after `is`, as written
/// (`Owned` and `IVault` of `contract Vault is Owned, IVault {`), each by
/// its last name and without its constructor's arguments (`Owned(msg.sender)`).
/// A value type's `is` (`type Shares is uint256`) names none.
pub fn bases(signature: &str) -> Vec<String> {
    let head = signature.split('{').next().unwrap_or("");
    let words: Vec<&str> = head.split_whitespace().collect();
    let declares = words
        .iter()
        .take(2)
        .any(|w| matches!(*w, "contract" | "interface"));
    if !declares {
        return Vec::new();
    }
    let Some(at) = head
        .match_indices("is")
        .find(|(at, _)| {
            let before = head[..*at].chars().last();
            let after = head[at + 2..].chars().next();
            before.is_some_and(char::is_whitespace) && after.is_some_and(char::is_whitespace)
        })
        .map(|(at, _)| at + 2)
    else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    let mut depth = 0usize;
    let mut part = String::new();
    for c in head[at..].chars().chain([',']) {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                let name = part.trim();
                let name = name.rsplit('.').next().unwrap_or(name).trim();
                if !name.is_empty() && !out.iter().any(|n| n == name) {
                    out.push(name.to_string());
                }
                part.clear();
            }
            c if depth == 0 => part.push(c),
            _ => {}
        }
    }
    out
}

/// The order Solidity looks a name up in from `class`: the class itself,
/// then its bases from the last written to the first, each base's own
/// bases merged in after it (C3, as `super` follows). `bases_of` gives each
/// class's bases as written ([`bases`]). A hierarchy C3 cannot order (or a
/// base not read) is read depth-first instead.
pub fn linearization(class: &str, bases_of: &dyn Fn(&str) -> Vec<String>) -> Vec<String> {
    fn go(
        class: &str,
        bases_of: &dyn Fn(&str) -> Vec<String>,
        depth: usize,
    ) -> Option<Vec<String>> {
        if depth > 32 {
            return None;
        }
        let bases = bases_of(class);
        let mut lists: Vec<Vec<String>> = Vec::new();
        for base in bases.iter().rev() {
            lists.push(go(base, bases_of, depth + 1)?);
        }
        lists.push(bases.iter().rev().cloned().collect());
        let mut out = vec![class.to_string()];
        loop {
            lists.retain(|l| !l.is_empty());
            if lists.is_empty() {
                return Some(out);
            }
            let head = lists
                .iter()
                .map(|l| &l[0])
                .find(|h| !lists.iter().any(|l| l[1..].contains(h)))?
                .clone();
            for l in &mut lists {
                if l[0] == head {
                    l.remove(0);
                }
            }
            out.push(head);
        }
    }
    go(class, bases_of, 0).unwrap_or_else(|| {
        let mut out: Vec<String> = Vec::new();
        let mut todo = vec![class.to_string()];
        while let Some(next) = todo.pop() {
            if out.contains(&next) || out.len() > 64 {
                continue;
            }
            for base in bases_of(&next) {
                todo.insert(0, base);
            }
            out.push(next);
        }
        out
    })
}

/// What a value a function is called on is known to be.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    /// `this`.
    Own,
    /// `super`.
    Super,
    /// Of a type said ([`type_of`]): exactly it where built there (`new
    /// Vault()`), else it or one below it.
    Typed(String, bool),
    /// At the end of a chain from a type or a function's result
    /// ([`THROUGH`], [`RETURNED`]): the root, then each field and call.
    Chain(String, Vec<String>),
    /// A contract's, an interface's or a library's name: `Math.min(…)`.
    TypeName(String),
    /// The chain's own (`msg`, `abi.encode`).
    Global,
    Unknown,
}

/// What the reader needs of the function a call is in.
struct Around<'a> {
    /// Its parameters' and locals' types (`None`: of no type read).
    bound: &'a HashMap<String, Option<String>>,
    /// The contract it is in.
    class: Option<&'a str>,
    /// The fields the file's contracts and structs declare, by owner and
    /// name.
    fields: &'a HashMap<(String, String), String>,
    /// What the file names a type by: its own types, what it imports by
    /// name (`M` of `Math`).
    types: &'a HashSet<String>,
    aliases: &'a HashMap<String, String>,
    /// The names of files it imports whole (`import * as X`).
    files: &'a HashSet<String>,
    /// The file's own functions, by name: `f(x)` is a call, not a
    /// conversion to a type of that name.
    functions: &'a HashSet<String>,
}

impl Around<'_> {
    /// Whether a bare name is a type's: one the file declares or imports,
    /// or one written as a type is (`IERC20`), no function of the file's.
    fn is_type(&self, name: &str) -> bool {
        self.types.contains(name)
            || self.aliases.contains_key(name)
            || (name.starts_with(|c: char| c.is_ascii_uppercase())
                && !self.functions.contains(name))
    }

    fn type_named(&self, name: &str) -> String {
        self.aliases
            .get(name)
            .cloned()
            .unwrap_or_else(|| name.to_string())
    }
}

/// `node` past its `expression` and parentheses.
fn unwrap(mut node: Node) -> Node {
    loop {
        match node.kind() {
            "expression" | "parenthesized_expression" | "call_argument"
                if node.named_child_count() == 1 =>
            {
                match node.named_child(0) {
                    Some(inner) => node = inner,
                    None => return node,
                }
            }
            _ => return node,
        }
    }
}

/// What a call calls: its `function`, past the call options a struct
/// expression writes (`to.call{value: v}`).
fn callee_of(call: Node) -> Option<Node> {
    let mut callee = unwrap(call.child_by_field_name("function")?);
    while callee.kind() == "struct_expression" {
        callee = unwrap(callee.child_by_field_name("type")?);
    }
    Some(callee)
}

/// What `value` is ([`Value`]), read from how it is written.
fn value_kind(value: Node, src: &str, around: &Around, depth: usize) -> Value {
    if depth > 12 {
        return Value::Unknown;
    }
    let value = unwrap(value);
    match value.kind() {
        "identifier" => {
            let name = text(value, src);
            match name {
                "this" => return Value::Own,
                "super" => return Value::Super,
                _ if GLOBALS.contains(&name) => return Value::Global,
                _ => {}
            }
            if let Some(ty) = around.bound.get(name) {
                return match ty {
                    Some(ty) => Value::Typed(ty.clone(), false),
                    None => Value::Unknown,
                };
            }
            if let Some(ty) = around
                .class
                .and_then(|class| around.fields.get(&(class.to_string(), name.to_string())))
            {
                return Value::Typed(ty.clone(), false);
            }
            if around.files.contains(name) {
                return Value::Global;
            }
            if around.is_type(name) {
                return Value::TypeName(around.type_named(name));
            }
            // A state variable a base declares.
            match around.class {
                Some(class) => Value::Chain(class.to_string(), vec![name.to_string()]),
                None => Value::Unknown,
            }
        }
        "primitive_type" | "meta_type_expression" => Value::Global,
        "type_cast_expression" => {
            let mut cursor = value.walk();
            let ty = value
                .named_children(&mut cursor)
                .find(|c| c.kind() == "primitive_type");
            match ty {
                Some(ty) => Value::Typed(primitive(text(ty, src)), false),
                None => Value::Unknown,
            }
        }
        "payable_conversion_expression" => Value::Typed("address".into(), false),
        "member_expression" => {
            let (Some(on), Some(field)) = (
                value.child_by_field_name("object"),
                value.child_by_field_name("property"),
            ) else {
                return Value::Unknown;
            };
            let field = text(field, src).to_string();
            // `X.Vault` of a file imported whole: its `Vault`.
            if unwrap(on).kind() == "identifier" && around.files.contains(text(unwrap(on), src)) {
                return Value::TypeName(around.type_named(&field));
            }
            match value_kind(on, src, around, depth + 1) {
                Value::Own => match around.class {
                    Some(class) => match around.fields.get(&(class.to_string(), field.clone())) {
                        Some(ty) => Value::Typed(ty.clone(), false),
                        None => Value::Chain(class.to_string(), vec![field]),
                    },
                    None => Value::Unknown,
                },
                Value::Typed(ty, _) if builtin_type(&ty) => Value::Unknown,
                Value::Typed(ty, _) => match around.fields.get(&(ty.clone(), field.clone())) {
                    Some(of) => Value::Typed(of.clone(), false),
                    None => Value::Chain(ty, vec![field]),
                },
                Value::Chain(root, mut steps) => {
                    steps.push(field);
                    Value::Chain(root, steps)
                }
                // A type declared in a contract or a library (`Ledger.Entry`).
                Value::TypeName(_) => Value::TypeName(field),
                Value::Super | Value::Global | Value::Unknown => Value::Unknown,
            }
        }
        "array_access" => {
            let Some(base) = value.child_by_field_name("base") else {
                return Value::Unknown;
            };
            match value_kind(base, src, around, depth + 1) {
                Value::Typed(ty, _) => match ty.strip_prefix("[]") {
                    Some(element) => Value::Typed(element.to_string(), false),
                    None => Value::Unknown,
                },
                Value::Chain(root, mut steps) => {
                    steps.push("[]".into());
                    Value::Chain(root, steps)
                }
                _ => Value::Unknown,
            }
        }
        "call_expression" => {
            let Some(callee) = callee_of(value) else {
                return Value::Unknown;
            };
            match callee.kind() {
                "new_expression" => match built(callee, src, around) {
                    Some(ty) => Value::Typed(ty, true),
                    None => Value::Unknown,
                },
                "identifier" => {
                    let name = text(callee, src);
                    if around.bound.contains_key(name) || BUILTINS.contains(&name) {
                        return Value::Unknown;
                    }
                    // `IERC20(token)`: the address as that type.
                    if around.is_type(name) {
                        return Value::Typed(around.type_named(name), false);
                    }
                    Value::Chain(format!("{RETURNED}{name}"), Vec::new())
                }
                "member_expression" => {
                    let (Some(on), Some(method)) = (
                        callee.child_by_field_name("object"),
                        callee.child_by_field_name("property"),
                    ) else {
                        return Value::Unknown;
                    };
                    let method = text(method, src);
                    match value_kind(on, src, around, depth + 1) {
                        Value::Own => match around.class {
                            Some(class) => {
                                Value::Chain(format!("{RETURNED}{class}#{method}"), Vec::new())
                            }
                            None => Value::Unknown,
                        },
                        Value::Typed(ty, _) | Value::TypeName(ty) if !builtin_type(&ty) => {
                            Value::Chain(format!("{RETURNED}{ty}#{method}"), Vec::new())
                        }
                        Value::Chain(root, mut steps) => {
                            steps.push(format!("{method}()"));
                            Value::Chain(root, steps)
                        }
                        _ => Value::Unknown,
                    }
                }
                _ => Value::Unknown,
            }
        }
        _ => Value::Unknown,
    }
}

/// The contract a `new` builds: `Vault` of `new Vault(…)` — none of an
/// array's (`new uint256[](n)`) or a byte string's.
fn built(new: Node, src: &str, around: &Around) -> Option<String> {
    let ty = new.child_by_field_name("name")?;
    let mut cursor = ty.walk();
    let inner = ty.named_children(&mut cursor).next()?;
    (inner.kind() == "user_defined_type")
        .then(|| type_of(inner, src, around.aliases))
        .flatten()
}

/// Each `using L for T` in force where `node` is: the file's own, and its
/// contract's (a base's are not inherited), as the libraries for each type
/// (`*` for every type). `using {f, g} for T` binds functions of a library
/// by their paths (`L.f`): the library they are in.
fn usings(
    root: Node,
    node: Node,
    src: &str,
    aliases: &HashMap<String, String>,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut scopes = vec![root];
    if let Some(class) = container_of(node).and_then(|c| c.child_by_field_name("body")) {
        scopes.push(class);
    }
    for scope in scopes {
        let mut cursor = scope.walk();
        for using in scope
            .named_children(&mut cursor)
            .filter(|c| c.kind() == "using_directive")
        {
            let ty = match using.child_by_field_name("source") {
                Some(source) if source.kind() == "any_source_type" => "*".to_string(),
                Some(source) => match type_of(source, src, aliases) {
                    Some(ty) => ty,
                    None => continue,
                },
                None => continue,
            };
            let mut c = using.walk();
            for part in using.named_children(&mut c) {
                let path = match part.kind() {
                    "type_alias" => Some(part),
                    "using_alias" => {
                        let mut c = part.walk();
                        part.named_children(&mut c)
                            .find(|n| n.kind() == "user_defined_type")
                    }
                    _ => None,
                };
                let Some(path) = path else {
                    continue;
                };
                let mut c = path.walk();
                let names: Vec<&str> = path
                    .named_children(&mut c)
                    .filter(|n| n.kind() == "identifier")
                    .map(|n| text(n, src))
                    .collect();
                // (A function by its library's path, `L.f`: the library; a
                // file's own function, `{f}`, none.)
                let library = match (part.kind(), names.as_slice()) {
                    ("type_alias", [.., last]) => Some(*last),
                    ("using_alias", [.., library, _]) => Some(*library),
                    _ => None,
                };
                if let Some(library) = library {
                    let library = aliases
                        .get(library)
                        .cloned()
                        .unwrap_or_else(|| library.to_string());
                    out.push((ty.clone(), library));
                }
            }
        }
    }
    out
}

/// The names a callable binds and the types it gives them: its parameters
/// and results, its locals, a `catch`'s and a `try`'s names.
fn bound_in(
    decl: Node,
    src: &str,
    aliases: &HashMap<String, String>,
) -> HashMap<String, Option<String>> {
    let mut out: HashMap<String, Option<String>> = HashMap::new();
    let mut stack = vec![decl];
    while let Some(node) = stack.pop() {
        if matches!(node.kind(), "parameter" | "variable_declaration")
            && let Some(name) = node.child_by_field_name("name")
        {
            let ty = node
                .child_by_field_name("type")
                .and_then(|t| type_of(t, src, aliases));
            let name = text(name, src).to_string();
            match out.get(&name) {
                // (Declared twice with two types: which, the place would
                // say.)
                Some(seen) if *seen != ty => {
                    out.insert(name, None);
                }
                Some(_) => {}
                None => {
                    out.insert(name, ty);
                }
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    out
}

/// The call sites of a Solidity file, each attributed to the innermost
/// callable of the outline around it.
pub fn calls(root: Node, src: &str, symbols: &[Located]) -> Vec<CallSite> {
    let callable: HashSet<&str> = symbols
        .iter()
        .filter(|l| crate::outline::is_callable(&l.symbol.kind))
        .map(|l| l.symbol.name.as_str())
        .collect();
    let functions: HashSet<String> = symbols
        .iter()
        .filter(|l| crate::outline::is_callable(&l.symbol.kind))
        .map(|l| l.symbol.name.clone())
        .collect();
    let types: HashSet<String> = symbols
        .iter()
        .filter(|l| {
            matches!(
                l.symbol.kind.as_str(),
                "class" | "interface" | "module" | "struct" | "enum" | "type" | "event" | "error"
            )
        })
        .map(|l| l.symbol.name.clone())
        .collect();
    let (aliases, files) = import_aliases(root, src);
    // The fields the file's contracts and structs declare: a value read
    // through one is of its type with no other file read.
    let mut fields: HashMap<(String, String), String> = HashMap::new();
    for (owner, name, ty) in context_fields(root, src, &aliases) {
        fields.insert((owner, name), ty);
    }
    let mut out = Vec::new();
    // (The node, and the callable around it: its name and declaration.)
    let mut stack: Vec<(Node, Option<(String, Node)>)> = vec![(root, None)];
    let mut bound: HashMap<usize, HashMap<String, Option<String>>> = HashMap::new();
    let mut using_at: HashMap<Option<usize>, Vec<(String, String)>> = HashMap::new();
    let none = HashMap::new();
    while let Some((node, enclosing)) = stack.pop() {
        let kind = node.kind();
        let own = FN_KINDS
            .contains(&kind)
            .then(|| callable_name(node, src))
            .flatten()
            .filter(|name| callable.contains(name.as_str()))
            .map(|name| (name, node));
        let current = own.or(enclosing);
        let line = node.start_position().row + 1;
        let caller = current.as_ref().map(|(name, _)| name.clone());
        let site = |callee: String, method: bool, receiver: Option<Receiver>| CallSite {
            caller: caller.clone(),
            callee,
            method,
            receiver,
            qualifier: None,
            arity: None,
            arguments: None,
            more_lists: 0,
            constant: None,
            line,
        };
        let decl = current.as_ref().map(|(_, decl)| *decl);
        let names = match decl {
            Some(decl) => bound
                .entry(decl.id())
                .or_insert_with(|| bound_in(decl, src, &aliases)),
            None => &none,
        };
        let class_node = container_of(node);
        let class = class_node.and_then(|c| name_of(c, src));
        let around = Around {
            bound: names,
            class: class.as_deref(),
            fields: &fields,
            types: &types,
            aliases: &aliases,
            files: &files,
            functions: &functions,
        };
        match kind {
            "call_expression" => {
                if let Some(callee) = callee_of(node) {
                    let first = out.len();
                    call_sites(callee, src, &around, root, &mut using_at, &site, &mut out);
                    let passed = passed(node);
                    for s in &mut out[first..] {
                        // (A library `using` binds takes the value as its
                        // first: its sites came marked with one more.)
                        s.arity = match s.arity {
                            Some(more) => passed.map(|n| n.saturating_add(more)),
                            None => passed,
                        };
                    }
                }
            }
            // `onlyOwner` on a function runs the modifier; `Owned(x)` on a
            // constructor (and `is Owned(x)` on its contract) runs the
            // base's constructor.
            "modifier_invocation" | "inheritance_specifier" => {
                let path = match kind {
                    "inheritance_specifier" => node
                        .child_by_field_name("ancestor_arguments")
                        .and(node.child_by_field_name("ancestor")),
                    _ => Some(node),
                };
                let name = path.and_then(|p| {
                    let mut cursor = p.walk();
                    p.named_children(&mut cursor)
                        .filter(|c| c.kind() == "identifier")
                        .last()
                        .map(|n| text(n, src).to_string())
                });
                let bases = class_node
                    .map(|c| {
                        let mut cursor = c.walk();
                        c.named_children(&mut cursor)
                            .filter(|n| n.kind() == "inheritance_specifier")
                            .filter_map(|n| n.child_by_field_name("ancestor"))
                            .filter_map(|n| type_of(n, src, &aliases))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                if let Some(name) = name {
                    let base = aliases.get(&name).cloned().unwrap_or(name.clone());
                    if kind == "inheritance_specifier" {
                        // (Run by the contract's own constructor, where it
                        // has one.)
                        let ctor = class_node.and_then(|c| own_constructor(c, &callable));
                        if let Some(ctor) = ctor {
                            let mut s = site(CONSTRUCTOR.into(), true, Some(Receiver::Type(base)));
                            s.caller = Some(ctor);
                            out.push(s);
                        }
                    } else if decl.is_some_and(|d| d.kind() == "constructor_definition")
                        && bases.contains(&base)
                    {
                        out.push(site(CONSTRUCTOR.into(), true, Some(Receiver::Type(base))));
                    } else {
                        out.push(site(name, false, None));
                    }
                }
            }
            _ => {}
        }
        // (In source order.)
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        for child in children.into_iter().rev() {
            stack.push((child, current.clone()));
        }
    }
    out
}

/// How many arguments a call passes, by position (`f(a, b)`) or by name
/// (`f({a: 1, b: 2})`).
fn passed(call: Node) -> Option<u8> {
    let mut cursor = call.walk();
    let arguments: Vec<Node> = call
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "call_argument")
        .collect();
    let named = arguments.first().map_or(0, |a| {
        let mut cursor = a.walk();
        a.named_children(&mut cursor)
            .filter(|c| c.kind() == "call_struct_argument")
            .count()
    });
    u8::try_from(named.max(arguments.len())).ok()
}

/// The name of the constructor a contract declares, where the outline has
/// one.
fn own_constructor(class: Node, callable: &HashSet<&str>) -> Option<String> {
    let body = class.child_by_field_name("body")?;
    let mut cursor = body.walk();
    let has = body
        .named_children(&mut cursor)
        .any(|c| c.kind() == "constructor_definition");
    (has && callable.contains(CONSTRUCTOR)).then(|| CONSTRUCTOR.to_string())
}

/// The fields of a file's contracts and structs, by owner and name, with
/// their types ([`Context::fields`]).
fn context_fields(
    root: Node,
    src: &str,
    aliases: &HashMap<String, String>,
) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "state_variable_declaration" | "struct_member" => {
                let owner = match node.kind() {
                    "struct_member" => node.parent().and_then(|b| b.parent()),
                    _ => container_of(node),
                };
                if let (Some(owner), Some(name), Some(ty)) = (
                    owner.and_then(|o| name_of(o, src)),
                    name_of(node, src),
                    node.child_by_field_name("type")
                        .and_then(|t| type_of(t, src, aliases)),
                ) {
                    out.push((owner, name, ty));
                }
                continue;
            }
            kind if FN_KINDS.contains(&kind) => continue,
            _ => {}
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    out
}

/// The sites one call's callee makes ([`calls`]).
fn call_sites(
    callee: Node,
    src: &str,
    around: &Around,
    root: Node,
    using_at: &mut HashMap<Option<usize>, Vec<(String, String)>>,
    site: &dyn Fn(String, bool, Option<Receiver>) -> CallSite,
    out: &mut Vec<CallSite>,
) {
    match callee.kind() {
        "identifier" => {
            let name = text(callee, src);
            // (A value called — a parameter of a function's type — is what
            // was passed; a type's name converts, or builds a struct.)
            if BUILTINS.contains(&name) || around.bound.contains_key(name) {
                return;
            }
            out.push(site(name.to_string(), false, None));
        }
        "new_expression" => {
            if let Some(ty) = built(callee, src, around) {
                out.push(site(CONSTRUCTOR.into(), true, Some(Receiver::Type(ty))));
            }
        }
        "member_expression" => {
            let (Some(on), Some(method)) = (
                callee.child_by_field_name("object"),
                callee.child_by_field_name("property"),
            ) else {
                return;
            };
            let method = text(method, src).to_string();
            let value = value_kind(on, src, around, 0);
            // The libraries `using` binds to the value's type (to every
            // type, where it is not known).
            let class_id = container_of(on).map(|c| c.id());
            let usings = using_at
                .entry(class_id)
                .or_insert_with(|| usings(root, on, src, around.aliases));
            let bound_libraries = |ty: Option<&str>| -> Vec<String> {
                let mut out: Vec<String> = Vec::new();
                for (for_type, library) in usings.iter() {
                    let applies = match ty {
                        Some(ty) => for_type == "*" || for_type == ty,
                        None => true,
                    };
                    if applies && !out.contains(library) {
                        out.push(library.clone());
                    }
                }
                out
            };
            let (receiver, libraries) = match &value {
                Value::Own => (Some(Some(Receiver::Own)), Vec::new()),
                Value::Super => (
                    Some(Some(Receiver::Declared(SUPER.to_string()))),
                    Vec::new(),
                ),
                Value::Typed(ty, _) if builtin_type(ty) => (None, bound_libraries(Some(ty))),
                Value::Typed(ty, exact) => (
                    Some(Some(match exact {
                        true => Receiver::Type(ty.clone()),
                        false => Receiver::Declared(ty.clone()),
                    })),
                    bound_libraries(Some(ty)),
                ),
                Value::Chain(root, steps) if steps.is_empty() => (
                    Some(Some(Receiver::Declared(root.clone()))),
                    bound_libraries(None),
                ),
                Value::Chain(root, steps) => (
                    Some(Some(Receiver::Declared(format!(
                        "{THROUGH}{root}|{}",
                        steps.join("|")
                    )))),
                    bound_libraries(None),
                ),
                Value::TypeName(ty) => (Some(Some(Receiver::Type(ty.clone()))), Vec::new()),
                Value::Global => (None, Vec::new()),
                Value::Unknown => (Some(None), bound_libraries(None)),
            };
            if let Some(receiver) = receiver {
                out.push(site(method.clone(), true, receiver));
            }
            for library in libraries {
                let mut bound = site(method.clone(), true, Some(Receiver::Type(library)));
                bound.arity = Some(1);
                out.push(bound);
            }
        }
        _ => {}
    }
}

/// Whether the function `name` of the file at `rel` is a Foundry test: a
/// `test…` (`testFuzz…`, `testFail…`) or `invariant…` function, in a test
/// file (`*.t.sol`).
pub fn is_test(rel: &str, name: &str) -> bool {
    rel.ends_with(".t.sol")
        && (name.starts_with("test")
            || name.starts_with("invariant")
            || name.starts_with("statefulFuzz"))
}

/// A test file's Foundry tests ([`is_test`]): each contract that has any
/// as a group of its own, named for it, and each test in it with the
/// contract as its scope — `forge test` tells them by both.
pub fn tests(rel: &str, source: &str) -> Vec<crate::runnables::Runnable> {
    use crate::runnables::{Runnable, RunnableKind};
    if !rel.ends_with(".t.sol") {
        return Vec::new();
    }
    let symbols = crate::outline::extract(source, "solidity");
    let mut out: Vec<Runnable> = Vec::new();
    for class in symbols.iter().filter(|s| s.kind == "class") {
        let inside: Vec<&crate::outline::Symbol> = symbols
            .iter()
            .filter(|s| {
                s.kind == "method"
                    && class.line < s.line
                    && s.line <= class.end_line
                    && is_test(rel, &s.name)
            })
            .collect();
        if inside.is_empty() {
            continue;
        }
        out.push(Runnable {
            kind: RunnableKind::Tests,
            name: class.name.clone(),
            line: class.line,
            span: (class.line, class.end_line.max(class.line)),
            scopes: Vec::new(),
        });
        out.extend(inside.into_iter().map(|t| Runnable {
            kind: RunnableKind::Test,
            name: t.name.clone(),
            line: t.line,
            span: (t.line, t.end_line.max(t.line)),
            scopes: vec![class.name.clone()],
        }));
    }
    out
}

/// What `forge test` is given to run `runnable` of the file at `path`
/// (relative to the folder holding `foundry.toml`, where it runs): a test
/// by its contract and its name, a contract's by the contract, the file's
/// by its path. Each name is a regular expression to forge, anchored so
/// that `VaultTest` is not also `VaultTestFork`.
pub fn forge_args(runnable: &crate::runnables::Runnable, path: &str) -> Vec<String> {
    use crate::runnables::RunnableKind;
    let mut args = vec!["test".to_string()];
    let contract = match runnable.kind {
        RunnableKind::Test => runnable.scopes.last().cloned(),
        _ => Some(runnable.name.clone()).filter(|n| !n.is_empty()),
    };
    match contract {
        Some(contract) => {
            args.push("--match-contract".into());
            args.push(format!("^{contract}$"));
            if runnable.kind == RunnableKind::Test {
                args.push("--match-test".into());
                args.push(format!("^{}$", runnable.name));
            }
        }
        None => {
            args.push("--match-path".into());
            args.push(path.to_string());
        }
    }
    args
}

/// The words of a declaration outside its parentheses, up to its body:
/// `function f(uint a) external view returns (uint)` says `function`, `f`,
/// `external`, `view`, `returns`.
fn outer_words(decl: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start: Option<usize> = None;
    for (i, c) in decl.char_indices() {
        let word = c == '_' || c == '$' || c.is_alphanumeric();
        if word && depth == 0 {
            start.get_or_insert(i);
            continue;
        }
        if let Some(s) = start.take() {
            out.push(&decl[s..i]);
        }
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            '{' | ';' if depth == 0 => return out,
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(&decl[s..]);
    }
    out
}

/// What a contract's function is to whoever calls it from outside: a
/// `public` or `external` one is what a transaction calls (a route, as an
/// RPC method is), `receive` and `fallback` what a payment or an unknown
/// call runs (a handler). A Foundry test file's `setUp` is run by the
/// runner before each test. An interface's and a library's functions are
/// none: an interface runs nothing, a library is called by contracts.
pub fn entry_kind(
    lines: &[&str],
    rel: &str,
    line1: usize,
    name: &str,
) -> Option<crate::outline::EntryKind> {
    use crate::outline::EntryKind;
    let start = line1.checked_sub(1).filter(|&i| i < lines.len())?;
    // The container: the nearest declaration above that opens one.
    let container = lines[..start].iter().rev().find_map(|l| {
        let words: Vec<&str> = l.split_whitespace().take(2).collect();
        match words.as_slice() {
            ["abstract", "contract", ..] | ["contract", ..] => Some("contract"),
            ["interface", ..] => Some("interface"),
            ["library", ..] => Some("library"),
            _ => None,
        }
    });
    if container != Some("contract") {
        return None;
    }
    if name == "setUp" && rel.ends_with(".t.sol") {
        return Some(EntryKind::Handler);
    }
    let decl: String = lines[start..lines.len().min(start + 24)].join("\n");
    let words = outer_words(&decl);
    match words.first().copied() {
        Some("receive" | "fallback") => Some(EntryKind::Handler),
        Some("function") if words.get(1).copied() == Some("(") => Some(EntryKind::Handler),
        Some("function") if words.iter().any(|w| matches!(*w, "public" | "external")) => {
            Some(EntryKind::Route)
        }
        _ => None,
    }
}

/// Whether a declaration is part of what its file offers others, as
/// Solidity's visibility says: a contract's `public` and `external`
/// functions and `public` state variables are its API, `internal` and
/// `private` ones are not (a state variable is `internal` unless it says);
/// a library's functions are its API unless `private` — an `internal` one
/// is how a library is used, copied into the contract that calls it; an
/// interface's are all `external`. A type, an event, an error, a modifier
/// and a constructor say no visibility: they are the API of what declares
/// them. A file's own functions and constants are its API. `parent` is the
/// kind of what declares a member (`class`, `interface`, `module` — a
/// library — or `struct`, `enum`), `None` at a file's top level.
pub fn is_public(decl: &str, parent: Option<&str>) -> bool {
    let words = outer_words(decl);
    let says = |w: &str| words.contains(&w);
    let Some(parent) = parent else {
        return true;
    };
    match parent {
        "struct" | "enum" | "interface" => return true,
        "module" => return !says("private"),
        _ => {}
    }
    let first = words.first().copied().unwrap_or("");
    match first {
        "function" => !(says("internal") || says("private")),
        "modifier" | "constructor" | "receive" | "fallback" | "event" | "error" | "struct"
        | "enum" | "type" | "contract" | "interface" | "library" | "abstract" => true,
        // A state variable.
        _ => says("public"),
    }
}

/// A NatSpec comment as the Markdown the doc cards render: `@title` first,
/// `@notice` (and the untagged text, which NatSpec reads as one) as the
/// summary, `@dev` under **Details**, `@param`s under **Parameters**,
/// `@return`s under **Returns**, `@author` under **Author**, `@inheritdoc`
/// under **See also** (the base whose docs these are) — and a
/// `@custom:…` tag, any other, a line as written. A tag runs on over the
/// lines below it until the next. Without a `@notice`, a `@dev` is the
/// summary.
pub fn natspec_markdown(s: &str) -> String {
    let mut tags: Vec<(&str, String)> = Vec::new();
    for line in s.lines() {
        let t = line.trim();
        if let Some(tag) = t.strip_prefix('@')
            && tag.starts_with(|c: char| c.is_ascii_alphabetic())
        {
            let (tag, rest) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
            tags.push((tag, rest.trim().to_string()));
            continue;
        }
        // (Its lines as written: a doc's Markdown, an example's fence.)
        match tags.last_mut() {
            Some((_, text)) => {
                text.push('\n');
                text.push_str(line.trim_end());
            }
            None if t.is_empty() => {}
            None => tags.push(("notice", line.trim_end().to_string())),
        }
    }
    for (_, text) in &mut tags {
        *text = text.trim().to_string();
    }
    let all = |which: &str| -> Vec<&str> {
        tags.iter()
            .filter(|(tag, text)| *tag == which && !text.is_empty())
            .map(|(_, text)| text.as_str())
            .collect()
    };
    let mut out: Vec<String> = Vec::new();
    for title in all("title") {
        out.push(format!("**{title}**"));
    }
    // (A developer's note alone is the summary, under no heading.)
    let notice = all("notice");
    let dev = all("dev");
    let (summary, details) = match notice.is_empty() {
        true => (dev, Vec::new()),
        false => (notice, dev),
    };
    if !summary.is_empty() {
        out.push(summary.join("\n\n"));
    }
    let mut section = |heading: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            out.push(format!("**{heading}**\n\n{}", lines.join("\n")));
        }
    };
    section("Details", details.into_iter().map(str::to_string).collect());
    section(
        "Parameters",
        all("param")
            .into_iter()
            .map(|p| match p.split_once(char::is_whitespace) {
                Some((name, rest)) => format!("- `{name}`: {}", rest.trim()),
                None => format!("- `{p}`"),
            })
            .collect(),
    );
    section(
        "Returns",
        all("return")
            .into_iter()
            .map(|r| format!("- {r}"))
            .collect(),
    );
    section(
        "Author",
        all("author").into_iter().map(str::to_string).collect(),
    );
    section(
        "See also",
        all("inheritdoc")
            .into_iter()
            .map(|base| format!("- `{base}`"))
            .collect(),
    );
    let known = [
        "title",
        "notice",
        "dev",
        "param",
        "return",
        "author",
        "inheritdoc",
    ];
    let others: Vec<String> = tags
        .iter()
        .filter(|(tag, _)| !known.contains(tag))
        .map(|(tag, text)| match text.is_empty() {
            true => format!("`@{tag}`"),
            false => format!("`@{tag}` {text}"),
        })
        .collect();
    if !others.is_empty() {
        out.push(others.join("\n"));
    }
    out.join("\n\n")
}

/// Solidity's imports: the file each `import` names, as written
/// (`./A.sol`, `@openzeppelin/contracts/token/ERC20/ERC20.sol`) — whatever
/// it takes of it (`{A, B as C}`, `* as X`, all).
pub const IMPORT_QUERY: &str = r#"
(import_directive source: (string) @source)
"#;

/// The files a Solidity file imports ([`IMPORT_QUERY`]), each by its path
/// as written, its quotes and escapes read.
pub fn imports(
    root: Node,
    src: &str,
    query: &tree_sitter::Query,
) -> Vec<crate::imports::RawImport> {
    use streaming_iterator::StreamingIterator;
    let mut out = Vec::new();
    let mut cursor = tree_sitter::QueryCursor::new();
    let mut matches = cursor.matches(query, root, src.as_bytes());
    while let Some(m) = matches.next() {
        for capture in m.captures {
            let literal = text(capture.node, src).trim();
            let inner = literal
                .strip_prefix(['"', '\''])
                .and_then(|l| l.strip_suffix(['"', '\'']))
                .unwrap_or("");
            let mut path = String::with_capacity(inner.len());
            let mut chars = inner.chars();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => path.extend(chars.next()),
                    c => path.push(c),
                }
            }
            if path.is_empty() || path.len() > 512 || out.len() >= 512 {
                continue;
            }
            out.push(crate::imports::RawImport {
                module: path,
                line: capture.node.start_position().row + 1,
                is_mod_decl: false,
            });
        }
    }
    out
}

/// Where a Solidity project's imports lead: its remappings, and the
/// folders that set where paths start (each holding a `foundry.toml`, a
/// `remappings.txt`, a Hardhat config or a `package.json`), deepest
/// first. Read once for a project ([`Layout::of`]).
#[derive(Debug, Clone, Default)]
pub struct Layout {
    remappings: Vec<Remapping>,
    bases: Vec<std::path::PathBuf>,
}

/// One remapping, `context:prefix=target`, from the folder its file is
/// in: an import from under `context` that begins with `prefix` is read
/// at `target` with the rest of its path.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Remapping {
    base: std::path::PathBuf,
    context: Option<std::path::PathBuf>,
    prefix: String,
    target: std::path::PathBuf,
}

/// What a Solidity import leads to ([`Layout::resolve`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// A file of the project.
    File(std::path::PathBuf),
    /// A package that is not among the project's files, by its name
    /// (`@openzeppelin/contracts`, `forge-std`).
    Package(String),
    /// Nothing: a path into the project to no file.
    Missing,
}

/// The names of the files that set where a Solidity project's paths
/// start.
const BASE_FILES: &[&str] = &[
    "foundry.toml",
    "remappings.txt",
    "hardhat.config.ts",
    "hardhat.config.js",
    "hardhat.config.cjs",
    "hardhat.config.mjs",
    "package.json",
];

/// `p` with its `.` and `..` worked out.
fn normalized(p: &std::path::Path) -> std::path::PathBuf {
    use std::path::Component;
    let mut out = std::path::PathBuf::new();
    for part in p.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The remappings a `remappings.txt` (a line each) or a `foundry.toml`
/// (its `remappings = [...]` lists, in any profile) writes.
fn remapping_lines(name: &str, text: &str) -> Vec<String> {
    if name == "remappings.txt" {
        return text
            .lines()
            .map(|l| l.split('#').next().unwrap_or("").trim().to_string())
            .filter(|l| l.contains('='))
            .collect();
    }
    let Ok(table) = text.parse::<toml::Table>() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut tables = vec![&table];
    while let Some(t) = tables.pop() {
        for (key, value) in t {
            match value {
                toml::Value::Array(list) if key == "remappings" => {
                    out.extend(list.iter().filter_map(|v| v.as_str()).map(str::to_string));
                }
                toml::Value::Table(inner) => tables.push(inner),
                _ => {}
            }
        }
    }
    out
}

impl Layout {
    /// The layout of the project at `root` with `files` (absolute), its
    /// remappings read with `read` (a remote project's, which cannot be
    /// read here, are none: `|_| None`).
    pub fn of(
        root: &std::path::Path,
        files: &[std::path::PathBuf],
        read: &dyn Fn(&std::path::Path) -> Option<String>,
    ) -> Layout {
        let mut bases: Vec<std::path::PathBuf> = files
            .iter()
            .filter(|f| {
                f.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| BASE_FILES.contains(&n))
            })
            .filter(|f| {
                // (A dependency's own, under `node_modules/` or `lib/`,
                // is that dependency's: its imports are not read.)
                !f.components().any(|c| c.as_os_str() == "node_modules")
            })
            .filter_map(|f| f.parent().map(std::path::Path::to_path_buf))
            .collect();
        bases.push(root.to_path_buf());
        bases.sort_by_key(|b| std::cmp::Reverse(b.components().count()));
        bases.dedup();
        let mut remappings = Vec::new();
        for base in &bases {
            for name in ["remappings.txt", "foundry.toml"] {
                let Some(text) = read(&base.join(name)) else {
                    continue;
                };
                for line in remapping_lines(name, &text) {
                    let (from, target) = line.split_once('=').unwrap_or_default();
                    let (context, prefix) = match from.split_once(':') {
                        Some((c, p)) => (Some(normalized(&base.join(c))), p),
                        None => (None, from),
                    };
                    let (prefix, target) = (prefix.trim(), target.trim());
                    if prefix.is_empty() || target.is_empty() {
                        continue;
                    }
                    let remapping = Remapping {
                        base: base.clone(),
                        context: context.filter(|c| c != base),
                        prefix: prefix.to_string(),
                        target: normalized(&base.join(target)),
                    };
                    if !remappings.contains(&remapping) {
                        remappings.push(remapping);
                    }
                }
            }
        }
        Layout { remappings, bases }
    }

    /// What the import of `spec` from the file `from` leads to, as solc
    /// with the project's remappings reads it: a path beginning `./` or
    /// `../` from the importing file's folder; any other through the
    /// remapping of the longest prefix that applies there, then from each
    /// base folder above the file, then as a dependency of one —
    /// `node_modules/<spec>`, or Foundry's `lib/<dep>/` with its `src/` or
    /// `contracts/` — and otherwise as the package it names.
    pub fn resolve(
        &self,
        spec: &str,
        from: &std::path::Path,
        has: &dyn Fn(&std::path::Path) -> bool,
    ) -> Found {
        let spec = spec.trim();
        if spec.is_empty() {
            return Found::Missing;
        }
        if spec.starts_with("./") || spec.starts_with("../") {
            let dir = from.parent().unwrap_or(from);
            let file = normalized(&dir.join(spec));
            return match has(&file) {
                true => Found::File(file),
                false => Found::Missing,
            };
        }
        let remapped = self
            .remappings
            .iter()
            .filter(|r| from.starts_with(&r.base))
            .filter(|r| r.context.as_ref().is_none_or(|c| from.starts_with(c)))
            .filter(|r| spec.starts_with(&r.prefix))
            .max_by_key(|r| {
                (
                    r.context.as_ref().map_or(0, |c| c.components().count()),
                    r.prefix.len(),
                    r.base.components().count(),
                )
            });
        if let Some(r) = remapped {
            let file = normalized(&r.target.join(&spec[r.prefix.len()..]));
            if has(&file) {
                return Found::File(file);
            }
        }
        let above: Vec<&std::path::PathBuf> =
            self.bases.iter().filter(|b| from.starts_with(b)).collect();
        // A package's name: its scope's and its own (`@scope/name`), or its
        // first part.
        let parts: Vec<&str> = spec.split('/').collect();
        let named = match parts.as_slice() {
            [scope, name, _, ..] if scope.starts_with('@') => Some((format!("{scope}/{name}"), 2)),
            [name, _, ..] => Some((name.to_string(), 1)),
            _ => None,
        };
        for base in &above {
            let file = normalized(&base.join(spec));
            if has(&file) {
                return Found::File(file);
            }
            for lib in ["node_modules", "lib"] {
                let file = normalized(&base.join(lib).join(spec));
                if has(&file) {
                    return Found::File(file);
                }
            }
            if let Some((name, skip)) = &named {
                let rest = parts[*skip..].join("/");
                for root in ["src", "contracts"] {
                    let file = normalized(&base.join("lib").join(name).join(root).join(&rest));
                    if has(&file) {
                        return Found::File(file);
                    }
                }
            }
        }
        // A remapping into the project's own folder to no file names
        // nothing; one into a dependency's (an empty `lib/forge-std/src`,
        // `node_modules`) names that dependency.
        if let Some(r) = remapped {
            let inside = r.target.strip_prefix(&r.base).unwrap_or(&r.target);
            let into_dependency = inside
                .components()
                .any(|c| c.as_os_str() == "node_modules" || c.as_os_str() == "lib");
            return match into_dependency {
                true => Found::Package(r.prefix.trim_end_matches('/').to_string()),
                false => Found::Missing,
            };
        }
        match named {
            Some((name, _)) => Found::Package(name),
            None => Found::Missing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::{Lang, parse};

    /// An import is read as solc reads it with the project's remappings: a
    /// relative path from the importer; a remapped prefix at its target
    /// (the longest, a context's first); a path from the project's folder;
    /// Foundry's `lib/<dep>/src` and a `node_modules` package. What is not
    /// among the files is its package, or nothing for a path into the
    /// project.
    #[test]
    fn a_solidity_import_is_read_as_solc_reads_it() {
        use std::path::{Path, PathBuf};
        let root = Path::new("/p");
        let rels = [
            "foundry.toml",
            "remappings.txt",
            "contracts/token/ERC20.sol",
            "contracts/utils/Math.sol",
            "test/ERC20.t.sol",
            "test/mocks/Mock.sol",
            "lib/solady/src/Lib.sol",
            "lib/other/contracts/Other.sol",
            "node_modules/@uniswap/v3-core/contracts/Pool.sol",
            "legacy/Old.sol",
        ];
        let files: Vec<PathBuf> = rels.iter().map(|r| root.join(r)).collect();
        let read = |p: &Path| {
            match p.to_str()? {
            "/p/remappings.txt" => Some(
                "@openzeppelin/contracts/=contracts/\n\
                 forge-std/=lib/forge-std/src/ # its tests' library\n\
                 legacy:@openzeppelin/contracts/=legacy/\n"
                    .to_string(),
            ),
            "/p/foundry.toml" => Some(
                "[profile.default]\nsrc = 'contracts'\nremappings = [\n  'solmate/=lib/solmate/src/',\n]\n"
                    .to_string(),
            ),
            _ => None,
        }
        };
        let layout = Layout::of(root, &files, &read);
        let has = |p: &Path| files.iter().any(|f| f == p);
        let at = |from: &str, spec: &str| layout.resolve(spec, &root.join(from), &has);
        let file = |rel: &str| Found::File(root.join(rel));
        let package = |name: &str| Found::Package(name.to_string());
        assert_eq!(
            at("test/ERC20.t.sol", "./mocks/Mock.sol"),
            file("test/mocks/Mock.sol")
        );
        assert_eq!(
            at("test/mocks/Mock.sol", "../../contracts/utils/Math.sol"),
            file("contracts/utils/Math.sol")
        );
        assert_eq!(at("test/ERC20.t.sol", "./Gone.sol"), Found::Missing);
        assert_eq!(
            at(
                "test/ERC20.t.sol",
                "@openzeppelin/contracts/token/ERC20.sol"
            ),
            file("contracts/token/ERC20.sol")
        );
        assert_eq!(
            at("test/ERC20.t.sol", "@openzeppelin/contracts/token/Gone.sol"),
            Found::Missing
        );
        assert_eq!(
            at("test/ERC20.t.sol", "forge-std/Test.sol"),
            package("forge-std")
        );
        assert_eq!(
            at("test/ERC20.t.sol", "solmate/auth/Owned.sol"),
            package("solmate")
        );
        assert_eq!(
            at("test/ERC20.t.sol", "contracts/utils/Math.sol"),
            file("contracts/utils/Math.sol")
        );
        assert_eq!(
            at("test/ERC20.t.sol", "solady/Lib.sol"),
            file("lib/solady/src/Lib.sol")
        );
        assert_eq!(
            at("test/ERC20.t.sol", "other/Other.sol"),
            file("lib/other/contracts/Other.sol")
        );
        assert_eq!(
            at("test/ERC20.t.sol", "@uniswap/v3-core/contracts/Pool.sol"),
            file("node_modules/@uniswap/v3-core/contracts/Pool.sol")
        );
        assert_eq!(
            at("test/ERC20.t.sol", "@chainlink/contracts/src/Feed.sol"),
            package("@chainlink/contracts")
        );
        assert_eq!(at("test/ERC20.t.sol", "Nowhere.sol"), Found::Missing);
        // A context's remapping is its folder's own.
        assert_eq!(
            at("legacy/Old.sol", "@openzeppelin/contracts/Old.sol"),
            file("legacy/Old.sol")
        );
        // A remote project's: no remappings, the rest from its files.
        let bare = Layout::of(root, &files, &|_| None);
        assert_eq!(
            bare.resolve("solady/Lib.sol", &root.join("test/ERC20.t.sol"), &has),
            file("lib/solady/src/Lib.sol")
        );
        assert_eq!(
            bare.resolve(
                "@openzeppelin/contracts/token/ERC20.sol",
                &root.join("test/ERC20.t.sol"),
                &has
            ),
            package("@openzeppelin/contracts")
        );
    }

    /// A NatSpec comment reads as Markdown: `@title` bold, `@notice` the
    /// summary, the rest each under its heading; a `@dev` alone is the
    /// summary. The fixture's docs come through the file's outline, `///`
    /// and `/** */` both.
    #[test]
    fn natspec_reads_as_markdown() {
        let md = natspec_markdown(
            "@title Vault\n@notice Holds ether.\n  It pays out.\n@dev Uses `call`.\n\
             @param to Where it goes.\n@param amount How much.\n@return sent Whether it went.\n\
             @author Clew\n@inheritdoc IVault\n@custom:security Audited.",
        );
        assert_eq!(
            md,
            "**Vault**\n\nHolds ether.\n  It pays out.\n\n**Details**\n\nUses `call`.\n\n\
             **Parameters**\n\n- `to`: Where it goes.\n- `amount`: How much.\n\n\
             **Returns**\n\n- sent Whether it went.\n\n**Author**\n\nClew\n\n\
             **See also**\n\n- `IVault`\n\n`@custom:security` Audited."
        );
        assert_eq!(natspec_markdown("@dev For the owner."), "For the owner.");
        assert_eq!(natspec_markdown("Plain words."), "Plain words.");
        let src = include_str!("../tests/fixtures/langs/a.sol");
        let (symbols, docs) = crate::docs::outline_and_peek(src, "solidity");
        let doc = |name: &str| {
            let at = symbols.iter().find(|s| s.name == name).expect(name).line;
            docs.get(&at).cloned().unwrap_or_default()
        };
        assert_eq!(
            doc("Shares"),
            "A share of the vault, a number of its own kind."
        );
        assert!(
            doc("Vault").starts_with("**A vault that holds ether for its owner.**"),
            "{}",
            doc("Vault")
        );
        assert!(
            doc("withdraw").contains("**Parameters**"),
            "{}",
            doc("withdraw")
        );
        assert_eq!(doc("FEE_BPS"), "", "a plain comment is no doc");
    }

    /// What a file offers others is what Solidity's visibility says: a
    /// contract's public and external functions and public state
    /// variables, not its internal or private ones; a library's functions
    /// unless private; every type, event, error and modifier.
    #[test]
    fn the_api_is_what_visibility_says() {
        let src = include_str!("../tests/fixtures/langs/a.sol");
        let items = crate::apidoc::build_file(src, "solidity");
        let public = |owner: &str, name: &str| {
            let (_, item) = items
                .iter()
                .flat_map(|d| {
                    std::iter::once((d.name.as_str(), d))
                        .chain(d.children.iter().map(|c| (d.name.as_str(), c)))
                })
                .find(|(o, c)| {
                    (*o == owner || owner.is_empty())
                        && c.name == name
                        && (owner.is_empty() || *o != c.name)
                })
                .unwrap_or_else(|| panic!("no {owner}.{name}"));
            item.public
        };
        for (owner, name) in [
            ("", "feeOf"),
            ("", "Unauthorized"),
            ("IVault", "deposit"),
            ("Owned", "owner"),
            ("Owned", "onlyOwner"),
            ("Ledger", "total"),
            ("Vault", "withdraw"),
            ("Vault", "State"),
            ("Vault", "receive"),
        ] {
            assert!(public(owner, name), "{owner}.{name}");
        }
        for (owner, name) in [
            ("Owned", "_open"),
            ("Vault", "entries"),
            ("Vault", "_open"),
            ("VaultTest", "vault"),
        ] {
            assert!(!public(owner, name), "{owner}.{name}");
        }
        assert!(!is_public("function f() private", Some("module")));
        assert!(is_public("uint256 public constant X = 1", Some("class")));
        assert!(!is_public("uint256 constant X = 1", Some("class")));
    }

    /// A contract's bases are what it is declared `is`, in written order,
    /// past their constructor arguments; `super` follows C3's order.
    #[test]
    fn bases_and_their_c3_order() {
        assert_eq!(
            crate::heritage::inherited_names(
                "abstract contract Vault is Owned(msg.sender), IVault, ERC20(\"V\", \"V\")",
                Some("solidity")
            ),
            ["Owned", "IVault", "ERC20"]
        );
        assert_eq!(bases("library L"), Vec::<String>::new());
        // The diamond of Solidity's docs: `contract D is B, C` over `A`.
        let of = |c: &str| -> Vec<String> {
            match c {
                "B" | "C" => vec!["A".to_string()],
                "D" => vec!["B".to_string(), "C".to_string()],
                _ => Vec::new(),
            }
        };
        assert_eq!(linearization("D", &of), ["D", "C", "B", "A"]);
    }

    /// Solidity's weak spots: inline assembly, an `unchecked` block, a
    /// low-level call, `selfdestruct`, `tx.origin` compared — counted in
    /// code, not in a comment or a string; a test file has none.
    #[test]
    fn weak_spots_of_a_contract() {
        let src = "contract W {\n    function f(address a) external {\n        \
                   unchecked { a; }\n        assembly { let x := 1 }\n        \
                   (bool ok, ) = a.call{value: 1}(\"\");\n        a.delegatecall(\"\");\n        \
                   require(tx.origin == msg.sender);\n        // a.send(1) in a comment\n    }\n\
                   function g() external { selfdestruct(payable(msg.sender)); }\n\
                   function h() external view returns (uint256) { return block.timestamp; }\n}\n";
        use crate::weakspots::{Reason, Risk};
        let spots = crate::weakspots::scan_file("src/W.sol", src, "solidity");
        let reasons = |name: &str| {
            spots
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.reasons.clone())
                .unwrap_or_default()
        };
        let f = reasons("f");
        for want in [
            Reason::Risky(Risk::Unchecked, 1),
            Reason::Risky(Risk::Unsafe, 1),
            Reason::Risky(Risk::LowLevelCall, 2),
            Reason::Risky(Risk::TxOrigin, 1),
        ] {
            assert!(f.contains(&want), "{want:?} in {f:?}");
        }
        assert_eq!(reasons("g"), [Reason::Risky(Risk::LowLevelCall, 1)]);
        assert!(reasons("h").is_empty(), "block.timestamp alone");
        assert!(crate::weakspots::scan_file("test/W.t.sol", src, "solidity").is_empty());
    }

    /// Reads every `.sol` file under `SOLIDITY_SWEEP_DIR` and says what the
    /// grammar could not — the files with errors, how much of each is under
    /// one, the slowest — and what Clew read of the rest: its outline, its
    /// docs, its calls and its imports, none of which may panic; then how
    /// many imports reach a file, and how many call sites of a project
    /// function land on one of its name. `SOLIDITY_SWEEP_MISSED=<name>`
    /// lists the sites of a name that landed on none,
    /// `SOLIDITY_SWEEP_FANNED=<name>` those whose caller reaches several.
    /// `SOLIDITY_SWEEP_DIR=<folder> cargo test -p clew-core --lib
    /// sweep_real_solidity -- --ignored --nocapture`
    #[test]
    #[ignore = "reads a folder of real Solidity named by SOLIDITY_SWEEP_DIR"]
    fn sweep_real_solidity() {
        let Ok(dir) = std::env::var("SOLIDITY_SWEEP_DIR") else {
            return;
        };
        let mut files = Vec::new();
        let mut stack = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "sol") {
                    files.push(path);
                }
            }
        }
        files.sort();
        let (mut clean, mut bytes, mut bad_bytes) = (0, 0usize, 0usize);
        let (mut symbols, mut documented, mut calls, mut imports) = (0, 0, 0, 0);
        let mut slowest = (std::time::Duration::ZERO, String::new());
        for path in &files {
            let Ok(text) = std::fs::read_to_string(path) else {
                continue;
            };
            let started = std::time::Instant::now();
            let Some(tree) = parse(&text, Lang::Solidity) else {
                println!("UNPARSED {}", path.display());
                continue;
            };
            let took = started.elapsed();
            if took > slowest.0 {
                slowest = (took, path.display().to_string());
            }
            bytes += text.len();
            symbols += crate::outline::extract(&text, "solidity").len();
            documented += crate::apidoc::build_file(&text, "solidity")
                .iter()
                .flat_map(|d| std::iter::once(d).chain(&d.children))
                .filter(|d| !d.doc.is_empty())
                .count();
            calls += crate::projectcalls::FileCalls::read(path, &text).map_or(0, |f| f.calls.len());
            imports += crate::imports::imports_of(&text, "solidity").len();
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
        println!(
            "{symbols} outline items, {documented} documented, {calls} call sites, {imports} imports"
        );
        // The project's call graph, each file's scope what its imports
        // resolve to ([`Layout`]): of the call sites whose callee the
        // project defines, how many land on a definition of that name.
        let root = std::path::PathBuf::from(std::env::var("SOLIDITY_SWEEP_DIR").unwrap());
        let layout = Layout::of(&root, &files, &|p| std::fs::read_to_string(p).ok());
        let on_disk: std::collections::HashSet<&std::path::PathBuf> = files.iter().collect();
        let has = |p: &std::path::Path| on_disk.contains(&p.to_path_buf());
        let mut sources = Vec::new();
        let mut defs = Vec::new();
        let mut scope: std::collections::HashMap<
            std::path::PathBuf,
            std::collections::HashSet<std::path::PathBuf>,
        > = std::collections::HashMap::new();
        let (mut internal, mut packages, mut missing) = (0, 0, 0);
        for path in &files {
            let Ok(text) = std::fs::read_to_string(path) else {
                continue;
            };
            for s in crate::outline::extract(&text, "solidity") {
                defs.push(crate::projectcalls::Def {
                    name: s.name,
                    kind: s.kind,
                    file: path.clone(),
                    line: s.line,
                });
            }
            let seen = scope.entry(path.clone()).or_default();
            for raw in crate::imports::imports_of(&text, "solidity") {
                match layout.resolve(&raw.module, path, &has) {
                    Found::File(file) => {
                        internal += 1;
                        seen.insert(file);
                    }
                    Found::Package(_) => packages += 1,
                    Found::Missing => missing += 1,
                }
            }
            sources.push((path.clone(), text));
        }
        // (What an imported file imports is in scope too: solc's
        // `import "x"` brings in all x declares, its imports' as well.)
        let direct = scope.clone();
        for (file, seen) in scope.iter_mut() {
            let mut stack: Vec<std::path::PathBuf> = seen.iter().cloned().collect();
            while let Some(next) = stack.pop() {
                for further in direct.get(&next).into_iter().flatten() {
                    if further != file && seen.insert(further.clone()) {
                        stack.push(further.clone());
                    }
                }
            }
        }
        println!(
            "imports: {internal} to project files, {packages} to packages, {missing} to nothing"
        );
        // (A type's conversion, an error's revert, a public variable's
        // getter call no function, and draw no arrow.)
        let defined: std::collections::HashSet<&str> = defs
            .iter()
            .filter(|d| crate::outline::is_callable(&d.kind))
            .map(|d| d.name.as_str())
            .collect();
        let asked = std::env::var("SOLIDITY_SWEEP_MISSED").unwrap_or_default();
        let graph = crate::projectcalls::ProjectCallGraph::build(defs.clone(), &sources, &scope);
        let mut by_caller: std::collections::HashMap<(&std::path::Path, &str), Vec<usize>> =
            std::collections::HashMap::new();
        for id in 0..graph.node_count() {
            let n = graph.node(id);
            by_caller
                .entry((n.file.as_path(), n.name.as_str()))
                .or_default()
                .push(id);
        }
        let (mut wanted, mut landed, mut several) = (0, 0, 0);
        let mut missed: std::collections::BTreeMap<String, usize> = Default::default();
        let mut fanned: std::collections::BTreeMap<String, usize> = Default::default();
        for (path, text) in &sources {
            let Some(read) = crate::projectcalls::FileCalls::read(path, text) else {
                continue;
            };
            for site in &read.calls {
                let Some(caller) = &site.caller else { continue };
                if !defined.contains(site.callee.as_str()) {
                    continue;
                }
                let Some(ids) = by_caller.get(&(path.as_path(), caller.as_str())) else {
                    continue;
                };
                wanted += 1;
                let targets = ids
                    .iter()
                    .flat_map(|&id| graph.callees_of(id))
                    .filter(|&&to| graph.node(to).name == site.callee)
                    .count();
                let hit = targets > 0 || ids.iter().any(|&id| graph.node(id).name == site.callee);
                if targets > 1 {
                    several += 1;
                    *fanned.entry(site.callee.clone()).or_default() += 1;
                    if std::env::var("SOLIDITY_SWEEP_FANNED").is_ok_and(|n| n == site.callee) {
                        let to: Vec<String> = ids
                            .iter()
                            .flat_map(|&id| graph.callees_of(id))
                            .map(|&to| graph.node(to))
                            .filter(|n| n.name == site.callee)
                            .map(|n| format!("{}:{}", n.file.display(), n.line))
                            .collect();
                        println!(
                            "  fanned {}:{} {caller} {:?} -> {to:?}",
                            path.display(),
                            site.line,
                            site.receiver
                        );
                    }
                }
                if hit {
                    landed += 1;
                } else {
                    *missed.entry(site.callee.clone()).or_default() += 1;
                    if site.callee == asked {
                        println!(
                            "  missed {}:{} {caller} {:?}",
                            path.display(),
                            site.line,
                            site.receiver
                        );
                    }
                }
            }
        }
        println!(
            "call sites to a project function: {wanted}, landed {landed} ({:.1}%), \
             {several} of them on more than one of the name",
            100.0 * landed as f64 / wanted.max(1) as f64
        );
        let mut missed: Vec<(usize, String)> = missed.into_iter().map(|(k, v)| (v, k)).collect();
        missed.sort_by(|a, b| b.cmp(a));
        println!("most missed: {:?}", &missed[..missed.len().min(40)]);
        let mut fanned: Vec<(usize, String)> = fanned.into_iter().map(|(k, v)| (v, k)).collect();
        fanned.sort_by(|a, b| b.cmp(a));
        println!("most fanned: {:?}", &fanned[..fanned.len().min(30)]);
    }

    /// Prints why a Solidity query does not compile, with the lines around
    /// it.
    #[test]
    #[ignore = "prints a Solidity query's error"]
    fn solidity_query_error() {
        for (name, query) in [("highlights", HIGHLIGHTS), ("tags", TAGS)] {
            match tree_sitter::Query::new(&Lang::Solidity.grammar(), query) {
                Ok(_) => println!("{name}: ok"),
                Err(e) => {
                    println!("{name}: {e:?}");
                    for (i, line) in query.lines().enumerate() {
                        if i + 3 >= e.row && i <= e.row + 2 {
                            println!("{i:4} {line}");
                        }
                    }
                }
            }
        }
    }

    /// Prints the tree of the Solidity file `SOLIDITY_DUMP` names.
    #[test]
    #[ignore = "prints the tree of the file SOLIDITY_DUMP names"]
    fn dump_solidity_tree() {
        let Ok(path) = std::env::var("SOLIDITY_DUMP") else {
            return;
        };
        let text = std::fs::read_to_string(path).unwrap();
        let tree = parse(&text, Lang::Solidity).unwrap();
        fn show(node: tree_sitter::Node, field: Option<&str>, depth: usize, text: &str) {
            if !node.is_named() {
                return;
            }
            let own = if node.named_child_count() == 0 {
                format!(" {:?}", &text[node.byte_range()])
            } else {
                String::new()
            };
            println!(
                "{}{}{}{} @{}",
                "  ".repeat(depth),
                field.map(|f| format!("{f}: ")).unwrap_or_default(),
                node.kind(),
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
}
