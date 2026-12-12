//! Swift as Clew reads it: what its outline, docs, call graph, imports and
//! test runner need beyond the grammar's tree.
//!
//! A Swift module is a SwiftPM target (`Sources/<Target>`, `Tests/<Target>`
//! or the `path:` its `Package.swift` gives it) or, with no manifest, the
//! whole project as an Xcode target is: its files see one another's
//! declarations with no import. An `import` names a module whole. So a call
//! is looked up by its receiver's type, then in the module and what it
//! imports — never by file. Each call site here says how its callee was
//! written (`f(x:)`, `self.f()`, `T.f()`, `T(…)`, `value.f()` with the
//! value's type where the code says it, `super.f()`, `.f()` of a type the
//! context gives), and with which argument labels, which pick among
//! overloads as the compiler does; the graph links them once every file is
//! read ([`crate::projectcalls`]).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use tree_sitter::Node;

use crate::outline::Located;
use crate::projectcalls::{CallSite, RETURNED, Receiver, SUPER, THROUGH};

/// How a call's arguments are written, in [`CallSite::arguments`]: each
/// argument's label (`_` for none) and, for each trailing closure, its
/// label or [`TRAILING`] for the first, unlabeled one — comma-separated.
pub const TRAILING: &str = "{}";

/// The qualifier of a call of an implicit member (`.free("map")`): a static
/// member of the type the context expects, which the call does not name.
pub const IMPLICIT: &str = ".";

fn text<'a>(node: Node, src: &'a str) -> &'a str {
    src.get(node.byte_range()).unwrap_or("")
}

/// The named children of `node`.
fn named(node: Node) -> Vec<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

/// The children of `node`, named or not.
fn all(node: Node) -> Vec<Node> {
    let mut cursor = node.walk();
    node.children(&mut cursor).collect()
}

/// Whether `name` starts with a capital letter: a type's, by Swift's
/// convention (a value's, a function's and a case's start lower-case).
fn capitalized(name: &str) -> bool {
    name.starts_with(|c: char| c.is_uppercase())
}

/// The name of the type a type node names: its last part (`Inner` of
/// `Outer.Inner`), with no generic arguments; through an optional, an
/// implicitly unwrapped optional, `some P` and `any P`. `None` for a
/// tuple's, a function's, an array's or a dictionary's: no type of the
/// project's methods are called on.
pub fn type_name(node: Node, src: &str) -> Option<String> {
    match node.kind() {
        "type_identifier" | "simple_identifier" => Some(text(node, src).to_string()),
        "user_type" => {
            let names: Vec<Node> = named(node)
                .into_iter()
                .filter(|n| n.kind() == "type_identifier")
                .collect();
            // A metatype, `A.Type`: the type `A`, whose static members are
            // called on it.
            let last = match names.as_slice() {
                [.., of, meta] if matches!(text(*meta, src), "Type" | "Protocol") => *of,
                [.., last] => *last,
                [] => return None,
            };
            Some(text(last, src).to_string())
        }
        "optional_type"
        | "opaque_type"
        | "existential_type"
        | "type_annotation"
        | "implicitly_unwrapped_type" => named(node)
            .into_iter()
            .filter(|n| !matches!(n.kind(), "type_modifiers" | "attribute"))
            .find_map(|n| type_name(n, src)),
        _ => None,
    }
}

/// The node of the type a declaration's `: T` says (a property's, a
/// parameter's).
fn annotated(decl: Node) -> Option<Node> {
    named(decl)
        .into_iter()
        .find(|n| n.kind() == "type_annotation")
}

/// The type after a declaration's `->`: a function's result.
fn result_type(decl: Node, src: &str) -> Option<String> {
    let children = all(decl);
    let arrow = children.iter().position(|c| c.kind() == "->")?;
    children[arrow + 1..]
        .iter()
        .find(|c| c.is_named())
        .and_then(|t| type_name(*t, src))
}

/// The name of the type `decl` (a class, struct, enum, actor, extension or
/// protocol declaration) declares or extends.
pub fn type_decl_name(decl: Node, src: &str) -> Option<String> {
    type_name(decl.child_by_field_name("name")?, src)
}

/// Whether `node` declares a type, or extends one.
fn is_type_decl(node: Node) -> bool {
    matches!(node.kind(), "class_declaration" | "protocol_declaration")
}

/// The type a member at `node` belongs to: the nearest type declaration
/// around it — an extension's, the type it extends.
pub fn owner_of(node: Node, src: &str) -> Option<String> {
    std::iter::successors(Some(node), |n| n.parent())
        .find(|n| is_type_decl(*n))
        .and_then(|decl| type_decl_name(decl, src))
}

/// The access level a declaration says (`private`, `fileprivate`,
/// `internal`, `package`, `public`, `open`), if any: `private(set)` says
/// only who may set it.
pub fn access<'a>(decl: Node, src: &'a str) -> Option<&'a str> {
    let modifiers = named(decl).into_iter().find(|n| n.kind() == "modifiers")?;
    named(modifiers)
        .into_iter()
        .filter(|m| m.kind() == "visibility_modifier")
        .map(|m| text(m, src))
        .find(|t| !t.contains('('))
}

/// Whether the declaration at `def` is its file's alone: `private` or
/// `fileprivate`, or a member of a type (or extension) declared so. No
/// other file's call reaches it.
pub fn file_local(def: Node, src: &str) -> bool {
    std::iter::successors(Some(def), |n| n.parent())
        .filter(|n| *n == def || is_type_decl(*n))
        .any(|n| matches!(access(n, src), Some("private" | "fileprivate")))
}

/// Whether the declaration at `def` has no body: a protocol's requirement
/// (a function, an `init`, a `subscript`, a property).
pub fn bodyless(def: Node) -> bool {
    def.kind() == "protocol_function_declaration"
        || def.parent().is_some_and(|p| p.kind() == "protocol_body")
        || (def.kind() == "init_declaration" && def.child_by_field_name("body").is_none())
}

/// Whether the property at `def` is computed (`var total: Int { … }`):
/// code run each time it is read, a method read as a property.
pub fn computed(def: Node) -> bool {
    def.kind() == "property_declaration" && def.child_by_field_name("computed_value").is_some()
}

/// Each parameter of the function, `init` or `subscript` declared at
/// `decl`, as the call sees it: its argument label (`_` for none), then
/// `=` where it has a default, `*` where it is variadic and `^` where it
/// takes a function (which a trailing closure passes) — comma-separated.
/// What a call's labels must fit ([`labels_fit`]).
pub fn parameter_labels(decl: Node, src: &str) -> String {
    let children = all(decl);
    let mut out: Vec<String> = Vec::new();
    for (i, c) in children.iter().enumerate() {
        if c.kind() != "parameter" {
            continue;
        }
        let label = c
            .child_by_field_name("external_name")
            .or_else(|| {
                named(*c)
                    .into_iter()
                    .find(|n| n.kind() == "simple_identifier")
            })
            .map_or("_", |n| text(n, src));
        // A subscript's parameters have no labels but those said apart.
        let label = match decl.kind() == "subscript_declaration"
            && c.child_by_field_name("external_name").is_none()
        {
            true => "_",
            false => label,
        };
        let mut entry = label.to_string();
        if children.get(i + 1).is_some_and(|n| n.kind() == "=") {
            entry.push('=');
        }
        let written = text(*c, src);
        if written.trim_end().ends_with("...") {
            entry.push('*');
        }
        if written.contains("->") {
            entry.push('^');
        }
        out.push(entry);
    }
    out.join(",")
}

/// Whether a call passing `arguments` (see [`TRAILING`]) fits a function
/// of `parameters` ([`parameter_labels`]), as Swift matches them: each
/// argument, in order, to the next parameter of its label, past the ones
/// with defaults and variadic ones; a variadic one takes the unlabeled
/// arguments after its first; the first trailing closure fills the next
/// parameter left that takes a function or has no default.
pub fn labels_fit(parameters: &str, arguments: &str) -> bool {
    let params: Vec<(&str, bool, bool, bool)> = parameters
        .split(',')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let label = p.trim_end_matches(['=', '*', '^']);
            let flags = &p[label.len()..];
            (
                label,
                flags.contains('='),
                flags.contains('*'),
                flags.contains('^'),
            )
        })
        .collect();
    let args: Vec<&str> = arguments.split(',').filter(|a| !a.is_empty()).collect();
    let mut p = 0;
    let mut a = 0;
    while a < args.len() {
        let arg = args[a];
        if arg == TRAILING {
            // The unlabeled trailing closure: the next parameter that takes
            // a function, or that must be passed.
            let Some(at) = params[p..]
                .iter()
                .position(|&(_, default, _, closure)| closure || !default)
            else {
                return false;
            };
            p += at + 1;
            a += 1;
            continue;
        }
        let Some(at) = params[p..].iter().position(|&(label, ..)| label == arg) else {
            return false;
        };
        // The ones passed over must be ones a call may leave out.
        if params[p..p + at]
            .iter()
            .any(|&(_, default, variadic, _)| !default && !variadic)
        {
            return false;
        }
        let variadic = params[p + at].2;
        p += at + 1;
        a += 1;
        if variadic {
            while a < args.len() && args[a] == "_" {
                a += 1;
            }
        }
    }
    params[p..]
        .iter()
        .all(|&(_, default, variadic, _)| default || variadic)
}

/// What a callable is named in the outline: a function's name (an
/// operator's sign), `init`, `deinit`, `subscript`, a computed property's
/// name.
fn callable_name(node: Node, src: &str) -> Option<String> {
    match node.kind() {
        "function_declaration" | "protocol_function_declaration" => {
            let name = node.child_by_field_name("name")?;
            Some(text(name, src).to_string())
        }
        "init_declaration" => Some("init".into()),
        "deinit_declaration" => Some("deinit".into()),
        "subscript_declaration" => Some("subscript".into()),
        "property_declaration" if computed(node) => property_name(node, src),
        _ => None,
    }
}

/// The name a property declares (the first, of `let a = 1, b = 2`).
fn property_name(node: Node, src: &str) -> Option<String> {
    let pattern = node.child_by_field_name("name")?;
    let name = pattern
        .child_by_field_name("bound_identifier")
        .or_else(|| {
            named(pattern)
                .into_iter()
                .find(|n| n.kind() == "simple_identifier")
        })?;
    Some(text(name, src).to_string())
}

/// The generic parameters in scope at `node` (its own and those of the
/// declarations around it), each with the first protocol or class it is
/// constrained to: `T` of `<T: Priced>` or `where T: Priced` is a
/// `Priced`, whose members a call on a `T` runs.
fn generics_at(node: Node, src: &str) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    for decl in std::iter::successors(Some(node), |n| n.parent()) {
        for child in named(decl) {
            match child.kind() {
                "type_parameters" => {
                    for p in named(child)
                        .into_iter()
                        .filter(|p| p.kind() == "type_parameter")
                    {
                        let parts = named(p);
                        let name = parts.iter().find(|n| n.kind() == "type_identifier");
                        let bound = parts
                            .iter()
                            .skip_while(|n| n.kind() != "type_identifier")
                            .skip(1)
                            .find_map(|n| type_name(*n, src));
                        if let (Some(name), Some(bound)) = (name, bound) {
                            out.entry(text(*name, src).to_string()).or_insert(bound);
                        }
                    }
                }
                "type_constraints" => {
                    let constraints = named(child)
                        .into_iter()
                        .flat_map(|c| std::iter::once(c).chain(named(c)))
                        .filter(|c| c.kind() == "inheritance_constraint");
                    for c in constraints {
                        let name = c
                            .child_by_field_name("constrained_type")
                            .and_then(|n| type_name(n, src));
                        let bound = c
                            .child_by_field_name("inherits_from")
                            .and_then(|n| type_name(n, src));
                        if let (Some(name), Some(bound)) = (name, bound) {
                            out.entry(name).or_insert(bound);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// What an expression is, as far as a call on it says whose method runs.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    /// `self` (or `Self`): the caller's own type.
    Own,
    /// `super`: the caller's type's superclass.
    Super,
    /// A type itself (`Cart` in `Cart.free(…)`): its static members.
    Type(String),
    /// A value of a type: its root a type (`Cart`), what a function returns
    /// (`→make`, `→Cart#make`), then the fields and methods read off it
    /// (`items`, `first()`), as [`THROUGH`] chains are written.
    Of(Vec<String>),
}

/// What a name in a function is bound to.
#[derive(Debug, Clone)]
enum Bound {
    /// A value of what this says.
    Typed(Value),
    /// A value of no type read: a closure's parameter, a loop's item.
    Opaque,
}

/// The file's own facts a call's receiver is read with.
#[derive(Default)]
struct FileFacts {
    /// Each type's (`""` for the file's top level) fields and their types.
    fields: HashMap<(String, String), String>,
    /// Each type alias with the type it names.
    aliases: HashMap<String, String>,
}

/// The function a call is in, and what its names are bound to.
struct Scope {
    name: String,
    owner: Option<String>,
    bound: HashMap<String, Bound>,
    generics: HashMap<String, String>,
}

impl Scope {
    /// A type as this scope names it: a generic parameter as what it is
    /// constrained to, `Self` as the scope's own type.
    fn real(&self, ty: String, facts: &FileFacts) -> String {
        let mut ty = ty;
        if ty == "Self"
            && let Some(own) = &self.owner
        {
            ty = own.clone();
        }
        if let Some(bound) = self.generics.get(&ty) {
            ty = bound.clone();
        }
        for _ in 0..4 {
            match facts.aliases.get(&ty) {
                Some(of) if *of != ty => ty = of.clone(),
                _ => break,
            }
        }
        ty
    }
}

/// The node an expression wraps without changing whose value it is: `x!`,
/// `x?`, `try x`, `await x`, `(x)`.
fn unwrapped(node: Node) -> Node {
    let mut node = node;
    for _ in 0..16 {
        let inner = match node.kind() {
            "postfix_expression" | "try_expression" | "await_expression" => node
                .child_by_field_name("target")
                .or_else(|| node.child_by_field_name("expr"))
                .or_else(|| named(node).into_iter().find(|n| n.kind() != "try_operator")),
            "tuple_expression" if node.named_child_count() == 1 => node.named_child(0),
            "parenthesized_expression" => node.named_child(0),
            _ => None,
        };
        match inner {
            Some(inner) => node = inner,
            None => break,
        }
    }
    node
}

/// A navigation's target and the member it names (`a.b`: `a`, `b`): the
/// target past an optional chain's `?`.
fn navigation<'t>(node: Node<'t>, src: &str) -> Option<(Node<'t>, Option<String>)> {
    let target = named(node)
        .into_iter()
        .find(|n| n.kind() != "navigation_suffix")?;
    let member = node
        .child_by_field_name("suffix")
        .filter(|s| s.kind() == "navigation_suffix")
        .or_else(|| {
            named(node)
                .into_iter()
                .find(|n| n.kind() == "navigation_suffix")
        })
        .and_then(|s| s.child_by_field_name("suffix"))
        .filter(|s| s.kind() == "simple_identifier")
        .map(|s| text(s, src).to_string());
    Some((target, member))
}

/// A call's callee and its suffix (`f` and `(x)` of `f(x)`); the grammar
/// takes `a + b.f(x)` for `(a + b.f)(x)`: the call is the last operand's.
fn callee_of(call: Node) -> Option<(Node, Node)> {
    let children = named(call);
    let suffix = *children.iter().find(|n| n.kind() == "call_suffix")?;
    let mut callee = *children.first()?;
    for _ in 0..8 {
        match callee.child_by_field_name("rhs") {
            Some(rhs)
                if callee.kind().ends_with("_expression")
                    && callee.kind() != "navigation_expression" =>
            {
                callee = rhs;
            }
            _ => break,
        }
    }
    Some((callee, suffix))
}

/// Whether a call's suffix is a subscript's (`a[0]`), not a call's.
fn subscripted(suffix: Node) -> bool {
    named(suffix)
        .into_iter()
        .find(|n| n.kind() == "value_arguments")
        .and_then(|a| a.child(0))
        .is_some_and(|open| open.kind() == "[")
}

/// The labels a call's suffix passes (see [`TRAILING`]), and how many.
fn arguments_of(suffix: Node, src: &str) -> (String, u8) {
    let mut out: Vec<String> = Vec::new();
    let mut trailing = 0;
    let mut label: Option<String> = None;
    for child in all(suffix) {
        match child.kind() {
            "value_arguments" => {
                for arg in named(child)
                    .into_iter()
                    .filter(|a| a.kind() == "value_argument")
                {
                    let name = arg
                        .child_by_field_name("name")
                        .map(|l| text(l, src).trim().to_string())
                        .filter(|l| !l.is_empty());
                    out.push(name.unwrap_or_else(|| "_".into()));
                }
            }
            "simple_identifier" => label = Some(text(child, src).to_string()),
            "lambda_literal" => {
                out.push(match (trailing, label.take()) {
                    (0, _) | (_, None) => TRAILING.to_string(),
                    (_, Some(label)) => label,
                });
                trailing += 1;
            }
            _ => {}
        }
    }
    let n = out.len().min(usize::from(u8::MAX - 3)) as u8;
    (out.join(","), n)
}

/// What the expression at `node` is, in `scope` (see [`Value`]).
fn value_of(node: Node, src: &str, scope: &Scope, facts: &FileFacts) -> Option<Value> {
    let node = unwrapped(node);
    match node.kind() {
        "self_expression" => Some(Value::Own),
        "super_expression" => Some(Value::Super),
        "simple_identifier" | "type_identifier" | "user_type" => {
            let name = text(node, src);
            if name == "Self" {
                return Some(Value::Own);
            }
            match scope.bound.get(name) {
                Some(Bound::Typed(v)) => return Some(v.clone()),
                Some(Bound::Opaque) => return None,
                None => {}
            }
            if capitalized(name) {
                return Some(Value::Type(scope.real(name.to_string(), facts)));
            }
            // A field of the caller's own type, read bare; else one of the
            // file's top level.
            if let Some(own) = &scope.owner {
                return Some(Value::Of(vec![own.clone(), name.to_string()]));
            }
            facts
                .fields
                .get(&(String::new(), name.to_string()))
                .map(|ty| Value::Of(vec![scope.real(ty.clone(), facts)]))
        }
        "navigation_expression" => {
            let (target, member) = navigation(node, src)?;
            let member = member?;
            match value_of(target, src, scope, facts)? {
                Value::Own => Some(Value::Of(vec![scope.owner.clone()?, member])),
                Value::Super => None,
                // A nested type (`Outer.Inner`), or a static field of one.
                Value::Type(_) if capitalized(&member) => {
                    Some(Value::Type(scope.real(member, facts)))
                }
                Value::Type(ty) => Some(Value::Of(vec![ty, member])),
                Value::Of(mut chain) => {
                    chain.push(member);
                    Some(Value::Of(chain))
                }
            }
        }
        "call_expression" => {
            let (callee, suffix) = callee_of(node)?;
            if subscripted(suffix) {
                return None;
            }
            let callee = unwrapped(callee);
            match callee.kind() {
                "simple_identifier" => {
                    let name = text(callee, src);
                    if scope.bound.contains_key(name) {
                        return None;
                    }
                    match capitalized(name) {
                        true => Some(Value::Of(vec![scope.real(name.to_string(), facts)])),
                        false => Some(Value::Of(vec![format!("{RETURNED}{name}")])),
                    }
                }
                "navigation_expression" => {
                    let (target, member) = navigation(callee, src)?;
                    let member = member?;
                    match value_of(target, src, scope, facts)? {
                        Value::Own => Some(Value::Of(vec![format!(
                            "{RETURNED}{}#{member}",
                            scope.owner.as_deref()?
                        )])),
                        Value::Super => None,
                        Value::Type(ty) if member == "init" => Some(Value::Of(vec![ty])),
                        Value::Type(_) if capitalized(&member) => {
                            Some(Value::Of(vec![scope.real(member, facts)]))
                        }
                        Value::Type(ty) => {
                            Some(Value::Of(vec![format!("{RETURNED}{ty}#{member}")]))
                        }
                        Value::Of(mut chain) => {
                            chain.push(format!("{member}()"));
                            Some(Value::Of(chain))
                        }
                    }
                }
                _ => None,
            }
        }
        // `x as! Cart`, `x as? Cart`: a `Cart`.
        "as_expression" => {
            let ty = named(node)
                .into_iter()
                .skip(1)
                .find_map(|n| type_name(n, src))?;
            Some(Value::Of(vec![scope.real(ty, facts)]))
        }
        _ => None,
    }
}

/// The receiver a call on `value` has ([`CallSite::receiver`]).
fn receiver_of(value: Value) -> Option<Receiver> {
    match value {
        Value::Own => Some(Receiver::Own),
        Value::Super => Some(Receiver::Declared(SUPER.to_string())),
        Value::Type(ty) => Some(Receiver::Type(ty)),
        Value::Of(chain) if chain.len() == 1 && !chain[0].starts_with(RETURNED) => {
            Some(Receiver::Declared(chain[0].clone()))
        }
        Value::Of(chain) => Some(Receiver::Declared(format!("{THROUGH}{}", chain.join("|")))),
    }
}

/// Read the file's fields and type aliases ([`FileFacts`]).
fn file_facts(root: Node, src: &str) -> FileFacts {
    let mut facts = FileFacts::default();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "typealias_declaration" => {
                let name = node
                    .child_by_field_name("name")
                    .map(|n| text(n, src).to_string());
                let target = node
                    .child_by_field_name("value")
                    .and_then(|n| type_name(n, src));
                if let (Some(name), Some(target)) = (name, target) {
                    facts.aliases.insert(name, target);
                }
                continue;
            }
            "property_declaration" | "protocol_property_declaration" => {
                if let Some((owner, name, ty)) = field_of(node, src) {
                    facts.fields.insert((owner, name), ty);
                }
                continue;
            }
            // A function's own names are no fields.
            "function_body" | "computed_property" | "lambda_literal" => continue,
            _ => {}
        }
        stack.extend(named(node));
    }
    facts
}

/// The field a property declaration at `node` declares: its type (or `""`
/// for the file's top level), its name and its type — the one said, or
/// the one of the value it starts as, where that is a type's `init`.
fn field_of(node: Node, src: &str) -> Option<(String, String, String)> {
    let parent = node.parent()?;
    let owner = match parent.kind() {
        "source_file" => String::new(),
        "class_body" | "enum_class_body" | "protocol_body" => owner_of(parent, src)?,
        _ => return None,
    };
    let name = property_name(node, src)?;
    let ty = annotated(node)
        .and_then(|t| type_name(t, src))
        .or_else(|| {
            let value = node.child_by_field_name("value")?;
            let value = unwrapped(value);
            if value.kind() != "call_expression" {
                return None;
            }
            let (callee, _) = callee_of(value)?;
            let callee = unwrapped(callee);
            let name = match callee.kind() {
                "simple_identifier" => text(callee, src).to_string(),
                "navigation_expression" => {
                    let (target, member) = navigation(callee, src)?;
                    match member.as_deref() {
                        Some("init") => text(target, src).to_string(),
                        Some(m) if capitalized(m) => m.to_string(),
                        _ => return None,
                    }
                }
                _ => return None,
            };
            capitalized(&name).then_some(name)
        })?;
    Some((owner, name, ty))
}

/// Every call site of the file at `root`, each with the callable it is in
/// (by its outline name), how its callee was written and the labels it
/// passes ([`TRAILING`]).
pub fn calls(root: Node, src: &str, symbols: &[Located]) -> Vec<CallSite> {
    let callable: HashSet<(usize, &str)> = symbols
        .iter()
        .filter(|l| crate::outline::is_callable(&l.symbol.kind))
        .map(|l| (l.symbol.line, l.symbol.name.as_str()))
        .collect();
    let facts = file_facts(root, src);
    let mut scopes: Vec<Scope> = Vec::new();
    let mut out = Vec::new();
    let mut stack: Vec<(Node, Option<usize>)> = vec![(root, None)];
    while let Some((node, enclosing)) = stack.pop() {
        let line = node.start_position().row + 1;
        let own = callable_name(node, src)
            .filter(|name| callable.contains(&(line, name.as_str())))
            .map(|name| {
                scopes.push(scope_of(node, name, src, &facts));
                scopes.len() - 1
            });
        let current = own.or(enclosing);
        if node.kind() == "call_expression"
            && let Some(at) = current
            && let Some(site) = site_of(node, src, &scopes[at], &facts)
        {
            out.push(site);
        }
        // A type declared in a function is no part of the function's
        // calls: its own methods are callables of their own.
        let next = match is_type_decl(node) {
            true => None,
            false => current,
        };
        let children = named(node);
        stack.extend(children.into_iter().rev().map(|c| (c, next)));
    }
    out
}

/// The scope of the callable declared at `decl`, named `name` in the
/// outline: its owner, generics, parameters and the locals its body binds.
fn scope_of(decl: Node, name: String, src: &str, facts: &FileFacts) -> Scope {
    let mut scope = Scope {
        name,
        owner: owner_of(decl, src),
        bound: HashMap::new(),
        generics: generics_at(decl, src),
    };
    for p in named(decl).into_iter().filter(|p| p.kind() == "parameter") {
        let parts = named(p);
        let Some(local) = parts.iter().rfind(|n| n.kind() == "simple_identifier") else {
            continue;
        };
        let ty = parts
            .iter()
            .rev()
            .find(|n| n.kind() != "simple_identifier" && n.kind() != "parameter_modifiers")
            .and_then(|t| type_name(*t, src));
        let bound = match ty {
            Some(ty) => Bound::Typed(Value::Of(vec![scope.real(ty, facts)])),
            None => Bound::Opaque,
        };
        scope.bound.insert(text(*local, src).to_string(), bound);
    }
    // A setter's `newValue`, an observer's `oldValue`: of the property's
    // type, which is no field to look a method up by here.
    for implicit in ["newValue", "oldValue", "error"] {
        scope.bound.insert(implicit.to_string(), Bound::Opaque);
    }
    // The locals, in source order, each read with what came before it.
    let mut stack: Vec<Node> = named(decl).into_iter().rev().collect();
    while let Some(node) = stack.pop() {
        match node.kind() {
            "property_declaration" => {
                if let Some(local) = property_name(node, src) {
                    let ty = annotated(node)
                        .and_then(|t| type_name(t, src))
                        .map(|ty| Value::Of(vec![scope.real(ty, facts)]))
                        .or_else(|| {
                            let value = node.child_by_field_name("value")?;
                            value_of(value, src, &scope, facts)
                                .filter(|v| matches!(v, Value::Of(_)))
                        });
                    let bound = ty.map_or(Bound::Opaque, Bound::Typed);
                    scope.bound.insert(local, bound);
                }
            }
            // `if let x = value`, `guard let x = value`: of the value's type,
            // unwrapped. (`if let x` alone is the field's value: unbound.)
            "if_statement" | "guard_statement" | "while_statement" => {
                let mut cursor = node.walk();
                let mut children: Vec<(Option<&str>, Node)> = Vec::new();
                if cursor.goto_first_child() {
                    loop {
                        children.push((cursor.field_name(), cursor.node()));
                        if !cursor.goto_next_sibling() {
                            break;
                        }
                    }
                }
                for (i, (field, child)) in children.iter().enumerate() {
                    if *field != Some("bound_identifier") {
                        continue;
                    }
                    let assigned = children.get(i + 1).is_some_and(|(_, n)| n.kind() == "=");
                    let value = children
                        .get(i + 2..)
                        .and_then(|rest| rest.iter().find(|(_, n)| n.is_named()))
                        .map(|(_, n)| *n)
                        .filter(|_| assigned);
                    if let Some(value) = value {
                        let bound = value_of(value, src, &scope, facts)
                            .filter(|v| matches!(v, Value::Of(_)))
                            .map_or(Bound::Opaque, Bound::Typed);
                        scope.bound.insert(text(*child, src).to_string(), bound);
                    }
                }
            }
            // Any other name a pattern binds (`if let x`, `for x in`, a
            // `case let`), and a closure's parameters: of no type read —
            // but where it shadows nothing (`if let cart` of a field
            // `cart: Cart?` is the field's value).
            "pattern" | "lambda_parameter" => {
                let name = node
                    .child_by_field_name("bound_identifier")
                    .or_else(|| node.child_by_field_name("name"))
                    .filter(|n| n.kind() == "simple_identifier");
                if let Some(name) = name {
                    let name = text(name, src).to_string();
                    let shorthand = node.kind() == "pattern"
                        && node
                            .next_sibling()
                            .is_none_or(|n| !matches!(n.kind(), "=" | "in"));
                    if !(shorthand && scope.owner.is_some()) {
                        scope.bound.entry(name).or_insert(Bound::Opaque);
                    }
                }
            }
            // A nested function's or type's names are its own.
            "function_declaration" | "class_declaration" | "protocol_declaration" => continue,
            _ => {}
        }
        stack.extend(named(node).into_iter().rev());
    }
    scope
}

/// The call site of the call at `node`, made in `scope`; `None` for a
/// subscript, a call of a closure a name holds, and one of no name.
fn site_of(node: Node, src: &str, scope: &Scope, facts: &FileFacts) -> Option<CallSite> {
    let (callee, suffix) = callee_of(node)?;
    if subscripted(suffix) {
        return None;
    }
    let callee = unwrapped(callee);
    let (arguments, arity) = arguments_of(suffix, src);
    let site = |name: String, method: bool, receiver: Option<Receiver>, qualifier: Option<&str>| {
        CallSite {
            caller: Some(scope.name.clone()),
            callee: name,
            method,
            receiver,
            qualifier: qualifier.map(str::to_string),
            arity: Some(arity),
            arguments: Some(arguments.clone()),
            more_lists: 0,
            constant: None,
            line: node.start_position().row + 1,
        }
    };
    match callee.kind() {
        "simple_identifier" => {
            let name = text(callee, src);
            if scope.bound.contains_key(name) {
                return None;
            }
            match capitalized(name) {
                // A type called: its `init`.
                true => Some(site(
                    "init".into(),
                    true,
                    Some(Receiver::Type(scope.real(name.to_string(), facts))),
                    None,
                )),
                false => Some(site(name.to_string(), false, None, None)),
            }
        }
        "navigation_expression" => {
            let (target, member) = navigation(callee, src)?;
            let member = member?;
            let value = value_of(target, src, scope, facts);
            // `Outer.Inner(…)`: the nested type's `init`.
            if capitalized(&member) && matches!(value, Some(Value::Type(_))) {
                return Some(site(
                    "init".into(),
                    true,
                    Some(Receiver::Type(scope.real(member, facts))),
                    None,
                ));
            }
            // A value of no type read whose receiver is a local name or a
            // chain: not every method of the name.
            Some(site(member, true, value.and_then(receiver_of), None))
        }
        // `.free("map")`: a static member of the type expected there.
        "prefix_expression" => {
            let target = callee.child_by_field_name("target")?;
            if target.kind() != "simple_identifier" || !text(callee, src).starts_with('.') {
                return None;
            }
            let name = text(target, src);
            (name != "init").then(|| site(name.to_string(), true, None, Some(IMPLICIT)))
        }
        _ => None,
    }
}

/// The standard library's protocols a standard type conforms to, that a
/// project extends (`extension StringProtocol { func wrapped() }`): where
/// a call on a `String` finds what the project adds to it.
pub fn standard_protocols(ty: &str) -> &'static [&'static str] {
    const COLLECTION: &[&str] = &[
        "RandomAccessCollection",
        "BidirectionalCollection",
        "MutableCollection",
        "RangeReplaceableCollection",
        "Collection",
        "Sequence",
    ];
    const INTEGER: &[&str] = &[
        "FixedWidthInteger",
        "BinaryInteger",
        "SignedInteger",
        "UnsignedInteger",
        "Numeric",
        "AdditiveArithmetic",
        "Comparable",
        "Hashable",
        "Equatable",
    ];
    match ty {
        "String" | "Substring" => &[
            "StringProtocol",
            "BidirectionalCollection",
            "RangeReplaceableCollection",
            "Collection",
            "Sequence",
            "Comparable",
            "Hashable",
            "Equatable",
        ],
        "Array" | "ArraySlice" | "ContiguousArray" => COLLECTION,
        "Dictionary" | "Set" | "Range" | "ClosedRange" => &["Collection", "Sequence"],
        "Int" | "Int8" | "Int16" | "Int32" | "Int64" | "UInt" | "UInt8" | "UInt16" | "UInt32"
        | "UInt64" => INTEGER,
        "Double" | "Float" | "Float16" | "Float80" | "CGFloat" => &[
            "BinaryFloatingPoint",
            "FloatingPoint",
            "Numeric",
            "AdditiveArithmetic",
            "Comparable",
            "Hashable",
            "Equatable",
        ],
        "Character" => &["Comparable", "Hashable", "Equatable"],
        _ => &[],
    }
}

/// Whether `name` is a method every standard collection, string,
/// optional or result has (`append`, `map`, `contains`): on a value whose
/// type the code does not say, most likely one of those, not a project
/// method of the name.
pub fn is_standard_method(name: &str) -> bool {
    matches!(
        name,
        "append"
            | "insert"
            | "remove"
            | "removeAll"
            | "removeFirst"
            | "removeLast"
            | "popLast"
            | "contains"
            | "first"
            | "last"
            | "map"
            | "compactMap"
            | "flatMap"
            | "filter"
            | "reduce"
            | "forEach"
            | "sorted"
            | "sort"
            | "reversed"
            | "joined"
            | "split"
            | "prefix"
            | "suffix"
            | "dropFirst"
            | "dropLast"
            | "enumerated"
            | "firstIndex"
            | "lastIndex"
            | "index"
            | "allSatisfy"
            | "min"
            | "max"
            | "starts"
            | "hasPrefix"
            | "hasSuffix"
            | "lowercased"
            | "uppercased"
            | "replacingOccurrences"
            | "components"
            | "trimmingCharacters"
            | "mapValues"
            | "merge"
            | "merging"
            | "updateValue"
            | "removeValue"
            | "mapError"
            | "get"
            | "hash"
            | "encode"
            | "isEqual"
            | "description"
    )
}

/// The standard library's functions a bare call names: never a project
/// function's, whatever it defines.
pub fn is_builtin(name: &str) -> bool {
    matches!(
        name,
        "print"
            | "debugPrint"
            | "dump"
            | "fatalError"
            | "precondition"
            | "preconditionFailure"
            | "assert"
            | "assertionFailure"
            | "min"
            | "max"
            | "abs"
            | "zip"
            | "stride"
            | "sequence"
            | "repeatElement"
            | "swap"
            | "type"
            | "readLine"
            | "numericCast"
            | "unsafeBitCast"
            | "unsafeDowncast"
            | "isKnownUniquelyReferenced"
            | "withExtendedLifetime"
            | "withUnsafePointer"
            | "withUnsafeMutablePointer"
            | "withUnsafeBytes"
            | "withUnsafeMutableBytes"
            | "withCheckedContinuation"
            | "withCheckedThrowingContinuation"
            | "withUnsafeContinuation"
            | "withUnsafeThrowingContinuation"
            | "withTaskGroup"
            | "withThrowingTaskGroup"
            | "withDiscardingTaskGroup"
            | "withTaskCancellationHandler"
            | "withVaList"
            | "autoreleasepool"
            | "MemoryLayout"
            // (A `defer { … }` the grammar reads as a call.)
            | "defer"
    )
}

/// What a file says for the graph, beyond its calls.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Context {
    /// Each type with what it inherits from or conforms to — an extension's
    /// type with what the extension conforms it to.
    pub types: Vec<(String, Vec<String>)>,
    /// Each type's fields (`""` for the file's top level), with their types.
    pub fields: Vec<(String, String, String)>,
    /// What each callable returns, by its definition line: a function's
    /// result, an `init`'s type, a computed property's type.
    pub returns: Vec<(usize, String)>,
    /// Each callable's parameters as a call fits them ([`parameter_labels`]),
    /// by its definition line.
    pub labels: Vec<(usize, String)>,
    /// Each type alias with the type it names.
    pub aliases: Vec<(String, String)>,
    /// A `Package.swift`'s targets ([`package_targets`]), encoded
    /// ([`Target::encode`]).
    pub targets: Vec<(String, String)>,
}

/// Read what `src` says for the graph ([`Context`]).
pub fn context(src: &str, symbols: &[Located]) -> Context {
    let Some(tree) = crate::highlight::parse(src, crate::highlight::Lang::Swift) else {
        return Context::default();
    };
    let root = tree.root_node();
    let facts = file_facts(root, src);
    let mut out = Context {
        aliases: facts
            .aliases
            .iter()
            .map(|(a, b)| (a.clone(), b.clone()))
            .collect(),
        fields: facts
            .fields
            .iter()
            .map(|((o, f), t)| (o.clone(), f.clone(), t.clone()))
            .collect(),
        ..Context::default()
    };
    out.aliases.sort();
    out.fields.sort();
    // A package's manifest: it imports `PackageDescription`.
    if src.contains("import PackageDescription") {
        out.targets = package_targets(src)
            .iter()
            .map(|t| (t.name.clone(), t.encode()))
            .collect();
    }
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if is_type_decl(node)
            && let Some(name) = type_decl_name(node, src)
        {
            let mut bases: Vec<String> = Vec::new();
            for child in named(node) {
                if child.kind() == "inheritance_specifier" {
                    let base = child
                        .child_by_field_name("inherits_from")
                        .or_else(|| child.named_child(0))
                        .and_then(|b| type_name(b, src));
                    bases.extend(base);
                }
            }
            bases.retain(|b| *b != name);
            out.types.push((name, bases));
        }
        stack.extend(named(node));
    }
    // Each callable's node, by its line and its outline name.
    let mut decls: HashMap<(usize, String), Node> = HashMap::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if let Some(name) = callable_name(node, src) {
            decls.insert((node.start_position().row + 1, name), node);
        }
        stack.extend(named(node));
    }
    for l in symbols
        .iter()
        .filter(|l| crate::outline::is_callable(&l.symbol.kind))
    {
        let Some(&decl) = decls.get(&(l.symbol.line, l.symbol.name.clone())) else {
            continue;
        };
        let owner = owner_of(decl, src);
        let returned = match decl.kind() {
            "init_declaration" => owner.clone(),
            "property_declaration" => annotated(decl).and_then(|t| type_name(t, src)),
            _ => result_type(decl, src),
        }
        .map(|ty| match (ty.as_str(), &owner) {
            ("Self", Some(own)) => own.clone(),
            _ => ty,
        });
        // A result of one of its own type parameters (`stored<T>(_: T) ->
        // T`) is whatever the call gives it: its bound where it has one,
        // else no type the code says.
        let own_generics = named(decl)
            .into_iter()
            .any(|n| n.kind() == "type_parameters")
            .then(|| generics_at(decl, src));
        let generic = |ty: &str| {
            named(decl)
                .into_iter()
                .filter(|n| n.kind() == "type_parameters")
                .flat_map(named)
                .filter_map(|p| named(p).into_iter().find(|n| n.kind() == "type_identifier"))
                .any(|n| text(n, src) == ty)
        };
        let returned = match returned {
            Some(ty) if generic(&ty) => own_generics.and_then(|g| g.get(&ty).cloned()),
            other => other,
        };
        if let Some(ty) = returned {
            out.returns.push((l.symbol.line, ty));
        }
        if decl.kind() != "property_declaration" {
            out.labels
                .push((l.symbol.line, parameter_labels(decl, src)));
        }
    }
    out
}

/// What a SwiftPM target is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    /// `.target`: a library's module.
    Library,
    /// `.executableTarget`: a program's.
    Executable,
    /// `.testTarget`.
    Test,
    /// `.macro`, `.plugin`, `.systemLibrary`, `.binaryTarget`.
    Other,
}

/// One target a `Package.swift` declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    pub kind: TargetKind,
    /// The folder its sources are in, as its `path:` says it (relative to
    /// the package's), where it says one.
    pub path: Option<String>,
    /// The executable product that names it, where one does: what `swift
    /// run` is told.
    pub product: Option<String>,
}

impl Target {
    /// Its kind, path and product in one string: what a file's
    /// [`crate::projectcalls::FileContext`] holds of it.
    pub fn encode(&self) -> String {
        let kind = match self.kind {
            TargetKind::Library => "lib",
            TargetKind::Executable => "exe",
            TargetKind::Test => "test",
            TargetKind::Other => "other",
        };
        format!(
            "{kind}\n{}\n{}",
            self.path.as_deref().unwrap_or(""),
            self.product.as_deref().unwrap_or("")
        )
    }

    /// [`Self::encode`] read back, with its name.
    pub fn decode(name: &str, encoded: &str) -> Target {
        let mut parts = encoded.split('\n');
        let kind = match parts.next() {
            Some("lib") => TargetKind::Library,
            Some("exe") => TargetKind::Executable,
            Some("test") => TargetKind::Test,
            _ => TargetKind::Other,
        };
        let some = |s: Option<&str>| s.filter(|s| !s.is_empty()).map(str::to_string);
        Target {
            name: name.to_string(),
            kind,
            path: some(parts.next()),
            product: some(parts.next()),
        }
    }

    /// The folders, relative to the package's, its sources may be in: the
    /// one its `path:` says, else those SwiftPM looks in.
    pub fn folders(&self) -> Vec<PathBuf> {
        if let Some(path) = &self.path {
            return vec![PathBuf::from(path.trim_end_matches('/'))];
        }
        let roots: &[&str] = match self.kind {
            TargetKind::Test => &["Tests", "Sources", "Source", "src", "srcs"],
            _ => &["Sources", "Source", "src", "srcs"],
        };
        roots
            .iter()
            .map(|root| Path::new(root).join(&self.name))
            .collect()
    }
}

/// Whether `file` is a package's manifest: `Package.swift`, or one for a
/// version of the tools (`Package@swift-6.2.swift`).
pub fn is_manifest(file: &Path) -> bool {
    file.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
        n == "Package.swift" || (n.starts_with("Package@swift") && n.ends_with(".swift"))
    })
}

/// The targets the manifest `src` declares: each `.target(…)`,
/// `.executableTarget(…)`, `.testTarget(…)` (and macro, plugin, system
/// library and binary target) by its `name:` and `path:`, with the
/// executable product that names it; not one named in another's
/// `dependencies:` (`.target(name: "Core")` there is a reference).
pub fn package_targets(src: &str) -> Vec<Target> {
    let Some(tree) = crate::highlight::parse(src, crate::highlight::Lang::Swift) else {
        return Vec::new();
    };
    let mut targets: Vec<(Node, Target)> = Vec::new();
    let mut products: Vec<(String, Vec<String>)> = Vec::new();
    let string_of = |node: Node| -> Option<String> {
        let node = unwrapped(node);
        (node.kind() == "line_string_literal")
            .then(|| text(node, src).trim_matches('"').to_string())
    };
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        stack.extend(named(node));
        if node.kind() != "call_expression" {
            continue;
        }
        let Some((callee, suffix)) = callee_of(node) else {
            continue;
        };
        let word = match callee.kind() {
            "prefix_expression" => callee.child_by_field_name("target").map(|t| text(t, src)),
            "navigation_expression" => navigation(callee, src)
                .and_then(|(_, m)| m)
                .map(|m| if m == "target" { "target" } else { "" })
                .filter(|m| !m.is_empty()),
            _ => None,
        };
        let Some(word) = word else {
            continue;
        };
        let mut name = None;
        let mut path = None;
        let mut names: Vec<String> = Vec::new();
        for args in named(suffix)
            .into_iter()
            .filter(|a| a.kind() == "value_arguments")
        {
            for arg in named(args)
                .into_iter()
                .filter(|a| a.kind() == "value_argument")
            {
                let label = arg.child_by_field_name("name").map(|l| text(l, src).trim());
                let Some(value) = arg.child_by_field_name("value") else {
                    continue;
                };
                match label {
                    Some("name") => name = string_of(value),
                    Some("path") => path = string_of(value),
                    Some("targets") => {
                        names.extend(named(value).into_iter().filter_map(string_of));
                    }
                    _ => {}
                }
            }
        }
        let Some(name) = name else {
            continue;
        };
        let kind = match word {
            "target" => TargetKind::Library,
            "executableTarget" => TargetKind::Executable,
            "testTarget" => TargetKind::Test,
            "macro" | "plugin" | "systemLibrary" | "binaryTarget" => TargetKind::Other,
            "executable" => {
                products.push((name, names));
                continue;
            }
            _ => continue,
        };
        targets.push((
            node,
            Target {
                name,
                kind,
                path,
                product: None,
            },
        ));
    }
    // A reference in another target's arguments is no target.
    let declared: Vec<Node> = targets.iter().map(|(n, _)| *n).collect();
    let mut out: Vec<Target> = targets
        .into_iter()
        .filter(|(node, _)| {
            !declared.iter().any(|other| {
                other.id() != node.id()
                    && other.start_byte() <= node.start_byte()
                    && node.end_byte() <= other.end_byte()
            })
        })
        .map(|(_, t)| t)
        .collect();
    for t in out.iter_mut().filter(|t| t.kind == TargetKind::Executable) {
        t.product = products
            .iter()
            .find(|(_, names)| names.contains(&t.name))
            .map(|(product, _)| product.clone());
    }
    out.sort_by_key(|t| t.name.clone());
    out.dedup_by(|a, b| a.name == b.name);
    out
}

/// The package (by its folder, the manifest's) and target `file` is in, of
/// the `manifests` (each package's folder with its targets): the deepest
/// package around it, and its target whose folder holds the file — the
/// target by SwiftPM's own folders (`Sources/<Target>`, `Tests/<Target>`)
/// where its manifest is not read. A file of a package in no target's
/// folder is the package's (`""`); one in no package, the project's.
pub fn module_of<'a>(
    file: &Path,
    manifests: impl IntoIterator<Item = (&'a Path, &'a [Target])>,
) -> Option<(PathBuf, String)> {
    let (dir, targets) = manifests
        .into_iter()
        .filter(|(dir, _)| file.starts_with(dir))
        .max_by_key(|(dir, _)| dir.components().count())?;
    let rel = file.strip_prefix(dir).ok()?;
    if rel.components().count() == 1 && is_manifest(file) {
        return Some((dir.to_path_buf(), "Package.swift".into()));
    }
    let found = targets
        .iter()
        .flat_map(|t| t.folders().into_iter().map(move |f| (f, t)))
        .filter(|(folder, _)| rel.starts_with(folder))
        // (A `path:` said over a folder SwiftPM would look in.)
        .max_by_key(|(folder, t)| (t.path.is_some(), folder.components().count()))
        .map(|(_, t)| t.name.clone());
    let conventional = || {
        let mut parts = rel.components().map(|c| c.as_os_str().to_string_lossy());
        let root = parts.next()?;
        let name = parts.next()?;
        parts.next()?;
        matches!(
            root.as_ref(),
            "Sources" | "Source" | "Tests" | "src" | "srcs"
        )
        .then(|| name.into_owned())
    };
    Some((
        dir.to_path_buf(),
        found.or_else(conventional).unwrap_or_default(),
    ))
}

/// The key a module's files share in the call graph: its package's folder
/// and its name; the project's, for a file in no package.
pub fn module_key(module: Option<&(PathBuf, String)>) -> String {
    match module {
        Some((dir, name)) => format!("swift\0{}\0{name}", dir.display()),
        None => "swift\0".to_string(),
    }
}

/// Whether the function `name` at 0-based line `at` of `lines` is a test:
/// one marked `@Test` (Swift Testing; on its own line, or on the lines of
/// attributes above it, however many lines their arguments run on), or an
/// XCTest method — `func test…()` of no parameters, in a file that
/// imports XCTest.
pub fn is_test(lines: &[&str], at: usize, name: &str) -> bool {
    // The declaration starts at its first attribute: its `func` may be
    // some lines below.
    let decl = (at..(at + 8).min(lines.len()))
        .find(|&i| lines[i].contains(&format!("func {name}")))
        .unwrap_or(at);
    let Some(own) = lines.get(decl) else {
        return false;
    };
    let before = own
        .find(&format!("func {name}"))
        .map_or(*own, |i| &own[..i]);
    let marked = |t: &str| {
        t.match_indices("@Test")
            .any(|(i, _)| !t[i + 5..].starts_with(|c: char| c.is_alphanumeric() || c == '_'))
    };
    if marked(before) {
        return true;
    }
    // Up the attribute lines (and the lines an attribute's arguments run
    // on: what has more `)` than `(` opens a run above it).
    let mut open = 0i32;
    for i in (decl.saturating_sub(24)..decl).rev() {
        let t = lines[i].trim();
        let depth = t.matches(')').count() as i32 - t.matches('(').count() as i32;
        let code = t.contains("func ") || t.ends_with('{') || t.ends_with('}');
        if open == 0
            && (code
                || (!t.starts_with('@') && !t.is_empty() && !t.starts_with("//") && depth <= 0))
        {
            break;
        }
        open = (open + depth).max(0);
        if marked(t) {
            return true;
        }
    }
    name.starts_with("test")
        && own.contains(&format!("func {name}()"))
        && lines
            .iter()
            .take(400)
            .any(|l| l.trim_start().starts_with("import XCTest") || l.contains("import XCTest"))
}

/// Swift's markup, as Markdown: the callouts of a doc comment (`-
/// Parameter x:`, a `- Parameters:` list, `- Returns:`, `- Throws:`,
/// `- Note:` and the rest) under headings of their own, DocC's double
/// backticks (``` ``Cart`` ```) as code. What a code block holds is left
/// as it is.
pub fn doc_markdown(doc: &str) -> String {
    let mut summary: Vec<String> = Vec::new();
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    // The section a line indented under a callout continues.
    let mut current: Option<(usize, usize)> = None;
    let mut in_parameters: Option<usize> = None;
    let mut fenced = false;
    let push = |sections: &mut Vec<(String, Vec<String>)>,
                heading: &str,
                line: String|
     -> (usize, usize) {
        let at = match sections.iter().position(|(h, _)| h == heading) {
            Some(at) => at,
            None => {
                sections.push((heading.to_string(), Vec::new()));
                sections.len() - 1
            }
        };
        sections[at].1.push(line);
        (at, sections[at].1.len() - 1)
    };
    for line in doc.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            fenced = !fenced;
        }
        let indent = line.len() - line.trim_start().len();
        let bullet = (!fenced)
            .then(|| {
                t.strip_prefix("- ")
                    .or_else(|| t.strip_prefix("* "))
                    .or_else(|| t.strip_prefix("+ "))
            })
            .flatten();
        if let Some(item) = bullet {
            // A parameter of a `- Parameters:` list.
            if let Some(under) = in_parameters
                && indent > under
                && let Some((name, rest)) = item.split_once(':')
                && !name.trim().contains(' ')
            {
                current = Some(push(
                    &mut sections,
                    "Parameters",
                    format!("- `{}`: {}", name.trim(), double_ticks(rest.trim())),
                ));
                continue;
            }
            if let Some((head, rest)) = item.split_once(':') {
                let head = head.trim();
                let (word, name) = head.split_once(' ').unwrap_or((head, ""));
                let rest = double_ticks(rest.trim());
                match word.to_ascii_lowercase().as_str() {
                    "parameter" if !name.is_empty() => {
                        in_parameters = None;
                        current = Some(push(
                            &mut sections,
                            "Parameters",
                            format!("- `{}`: {rest}", name.trim()),
                        ));
                        continue;
                    }
                    "parameters" if name.is_empty() => {
                        in_parameters = Some(indent);
                        current = None;
                        continue;
                    }
                    "returns" | "throws" if name.is_empty() => {
                        in_parameters = None;
                        let heading = if word.eq_ignore_ascii_case("returns") {
                            "Returns"
                        } else {
                            "Throws"
                        };
                        current = Some(push(&mut sections, heading, rest));
                        continue;
                    }
                    callout if name.is_empty() => {
                        if let Some(heading) = callout_heading(callout) {
                            in_parameters = None;
                            current = Some(push(&mut sections, heading, rest));
                            continue;
                        }
                    }
                    _ => {}
                }
            }
        }
        // A line under a callout, indented past it: more of it.
        if let Some((s, i)) = current
            && !fenced
            && indent > 0
            && !t.is_empty()
        {
            let entry = &mut sections[s].1[i];
            entry.push(' ');
            entry.push_str(&double_ticks(t));
            continue;
        }
        if !t.is_empty() || fenced {
            current = None;
            in_parameters = None;
        }
        if t.is_empty() && !fenced && summary.last().is_some_and(|l| l.trim().is_empty()) {
            continue;
        }
        summary.push(match fenced || t.starts_with("```") {
            true => line.to_string(),
            false => double_ticks(line),
        });
    }
    let mut out: Vec<String> = Vec::new();
    let summary = summary.join("\n").trim().to_string();
    if !summary.is_empty() {
        out.push(summary);
    }
    for (heading, lines) in sections {
        let joint = match lines.first().is_some_and(|l| l.starts_with("- ")) {
            true => "\n",
            false => "\n\n",
        };
        out.push(format!("**{heading}**\n\n{}", lines.join(joint)));
    }
    out.join("\n\n")
}

/// The heading a callout of Swift's markup is shown under; `None` for a
/// word that is none (a list item that only starts like one).
fn callout_heading(word: &str) -> Option<&'static str> {
    Some(match word {
        "note" => "Note",
        "important" => "Important",
        "warning" => "Warning",
        "attention" => "Attention",
        "tip" => "Tip",
        "experiment" => "Experiment",
        "precondition" => "Precondition",
        "postcondition" => "Postcondition",
        "requires" => "Requires",
        "invariant" => "Invariant",
        "complexity" => "Complexity",
        "seealso" => "See also",
        "since" => "Since",
        "version" => "Version",
        "author" | "authors" => "Author",
        "copyright" => "Copyright",
        "date" => "Date",
        "bug" => "Bug",
        "todo" => "To do",
        "remark" => "Remark",
        "recommended" | "recommendedover" => "Recommended",
        _ => return None,
    })
}

/// DocC's ``` ``Symbol`` ``` link as plain code: `` `Symbol` ``.
fn double_ticks(line: &str) -> String {
    line.replace("``", "`")
}

/// The 0-based lines of `source` a `#if` leaves out when built for the
/// operating system `os` and the architecture `arch` (Rust's names:
/// `macos`, `x86_64`): the branches whose condition is false — known only
/// from `os(…)` and `arch(…)`, and `!`, `&&`, `||` of those. Anything else
/// (`DEBUG`, `canImport(…)`, `swift(>=5.9)`, `compiler(…)`) is the
/// build's to say, and leaves its branches as they are.
pub fn inactive_lines(source: &str, os: &str, arch: &str) -> HashSet<usize> {
    // Each open `#if`: whether a branch of it was taken (`Some(true)`),
    // may have been (`None`), or none was; and whether the branch now open
    // is dropped.
    struct Open {
        taken: Option<bool>,
        dropped: bool,
    }
    let mut stack: Vec<Open> = Vec::new();
    let mut out = HashSet::new();
    let dropped = |stack: &[Open]| stack.iter().any(|o| o.dropped);
    for (i, line) in source.lines().enumerate() {
        let t = line.trim();
        let directive = |word: &str| {
            t.strip_prefix(word)
                .filter(|rest| rest.is_empty() || rest.starts_with([' ', '\t', '(', '!']))
        };
        if let Some(cond) = directive("#if") {
            let value = condition(cond, os, arch);
            stack.push(Open {
                taken: value,
                dropped: value == Some(false),
            });
            if dropped(&stack[..stack.len() - 1]) {
                out.insert(i);
            }
            continue;
        }
        if let Some(cond) = directive("#elseif") {
            if dropped(&stack[..stack.len().saturating_sub(1)]) {
                out.insert(i);
            }
            if let Some(open) = stack.last_mut() {
                let value = condition(cond, os, arch);
                match open.taken {
                    Some(true) => open.dropped = true,
                    _ => {
                        open.dropped = value == Some(false);
                        open.taken = match (open.taken, value) {
                            (_, Some(true)) => Some(true),
                            (None, _) | (_, None) => None,
                            _ => Some(false),
                        };
                    }
                }
            }
            continue;
        }
        if directive("#else").is_some() {
            if dropped(&stack[..stack.len().saturating_sub(1)]) {
                out.insert(i);
            }
            if let Some(open) = stack.last_mut() {
                open.dropped = open.taken == Some(true);
                open.taken = Some(true);
            }
            continue;
        }
        if directive("#endif").is_some() {
            stack.pop();
            if dropped(&stack) {
                out.insert(i);
            }
            continue;
        }
        if dropped(&stack) {
            out.insert(i);
        }
    }
    out
}

/// The value of a `#if` condition built for `os` and `arch`: `None` where
/// it depends on what the build says.
fn condition(cond: &str, os: &str, arch: &str) -> Option<bool> {
    let cond = cond.split("//").next().unwrap_or(cond);
    let tokens: Vec<char> = cond.chars().collect();
    let mut at = 0;
    let value = or_of(&tokens, &mut at, os, arch);
    let rest: String = tokens[at.min(tokens.len())..].iter().collect();
    match rest.trim().is_empty() {
        true => value,
        false => None,
    }
}

fn skip_space(tokens: &[char], at: &mut usize) {
    while *at < tokens.len() && tokens[*at].is_whitespace() {
        *at += 1;
    }
}

/// `a || b || …`, three-valued.
fn or_of(tokens: &[char], at: &mut usize, os: &str, arch: &str) -> Option<bool> {
    let mut value = and_of(tokens, at, os, arch);
    loop {
        skip_space(tokens, at);
        if tokens.get(*at..*at + 2) == Some(&['|', '|']) {
            *at += 2;
            let right = and_of(tokens, at, os, arch);
            value = match (value, right) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            };
        } else {
            return value;
        }
    }
}

/// `a && b && …`, three-valued.
fn and_of(tokens: &[char], at: &mut usize, os: &str, arch: &str) -> Option<bool> {
    let mut value = unary(tokens, at, os, arch);
    loop {
        skip_space(tokens, at);
        if tokens.get(*at..*at + 2) == Some(&['&', '&']) {
            *at += 2;
            let right = unary(tokens, at, os, arch);
            value = match (value, right) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            };
        } else {
            return value;
        }
    }
}

/// `!a`, `(a)`, `os(X)`, `arch(X)`, or a name or test of the build's.
fn unary(tokens: &[char], at: &mut usize, os: &str, arch: &str) -> Option<bool> {
    skip_space(tokens, at);
    match tokens.get(*at) {
        Some('!') => {
            *at += 1;
            unary(tokens, at, os, arch).map(|v| !v)
        }
        Some('(') => {
            *at += 1;
            let value = or_of(tokens, at, os, arch);
            skip_space(tokens, at);
            if tokens.get(*at) == Some(&')') {
                *at += 1;
            }
            value
        }
        _ => {
            let start = *at;
            while *at < tokens.len() && (tokens[*at].is_alphanumeric() || tokens[*at] == '_') {
                *at += 1;
            }
            let word: String = tokens[start..*at].iter().collect();
            skip_space(tokens, at);
            let mut argument = String::new();
            if tokens.get(*at) == Some(&'(') {
                let mut depth = 0;
                while let Some(&c) = tokens.get(*at) {
                    *at += 1;
                    match c {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ if depth == 1 => argument.push(c),
                        _ => {}
                    }
                }
            }
            let argument = argument.trim();
            match word.as_str() {
                "os" => swift_os(os).map(|own| own == argument),
                "arch" => swift_arch(arch).map(|own| own == argument),
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            }
        }
    }
}

/// Swift's name for the operating system Rust names `os`.
fn swift_os(os: &str) -> Option<&'static str> {
    Some(match os {
        "macos" => "macOS",
        "linux" => "Linux",
        "windows" => "Windows",
        "ios" => "iOS",
        "android" => "Android",
        "freebsd" => "FreeBSD",
        "openbsd" => "OpenBSD",
        _ => return None,
    })
}

/// Swift's name for the architecture Rust names `arch`.
fn swift_arch(arch: &str) -> Option<&'static str> {
    Some(match arch {
        "x86_64" => "x86_64",
        "aarch64" => "arm64",
        "x86" => "i386",
        "arm" => "arm",
        "wasm32" => "wasm32",
        "powerpc64" => "powerpc64",
        "s390x" => "s390x",
        _ => return None,
    })
}

/// Whether the Swift declaration `signature` (its modifiers and its
/// keyword: what the Docs page shows) says `public` or `open`.
fn says_public(signature: &str) -> bool {
    let head = signature.split(['{', '(', '=']).next().unwrap_or(signature);
    head.split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(|w| w == "public" || w == "open")
}

/// Whether the Swift declaration `signature` says `private` or
/// `fileprivate` (not `private(set)`, which says who may set it).
fn says_private(signature: &str) -> bool {
    let head = signature.split(['{', '=']).next().unwrap_or(signature);
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut rest = head;
    while let Some(start) = rest.find(word) {
        let end = rest[start..]
            .find(|c| !word(c))
            .map_or(rest.len(), |e| start + e);
        let after = &rest[end..];
        if matches!(&rest[start..end], "private" | "fileprivate") && !after.starts_with('(') {
            return true;
        }
        rest = after;
    }
    false
}

/// Whether a Swift declaration is the module's API — the Docs page's
/// public. In a library (a file that says `public` or `open` anywhere),
/// what says so: `public`, `open`; a protocol's requirements as the
/// protocol is, an enum's cases as the enum is, a `public extension`'s
/// members. In an app's code, which no other module imports, everything
/// the module shares — `internal`, the default, as Java's
/// package-private is counted. `private` and `fileprivate` never; nothing
/// in a type that is not.
pub fn is_public(
    signature: &str,
    kind: &str,
    parent: Option<(&str, &str, bool)>,
    library: bool,
) -> bool {
    if says_private(signature) {
        return false;
    }
    match parent {
        Some((_, _, false)) => false,
        Some((parent_kind, parent_signature, true)) => {
            !library
                || says_public(signature)
                || parent_kind == "interface"
                || (parent_kind == "enum" && kind == "variant")
                || (parent_kind == "impl" && says_public(parent_signature))
        }
        None if kind == "impl" => true,
        None => !library || says_public(signature),
    }
}

/// Whether the Swift file `source` is a library's: it says `public` or
/// `open` of something.
pub fn is_library_file(source: &str) -> bool {
    source.lines().any(|l| {
        let t = l.trim_start();
        !t.starts_with("//")
            && t.split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|w| w == "public" || w == "open")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_fit_as_swift_matches_them() {
        // `price(quantity:)`.
        assert!(labels_fit("quantity", "quantity"));
        assert!(!labels_fit("quantity", "_"));
        assert!(!labels_fit("quantity", ""));
        // `add(_:)`, and a default left out or passed.
        assert!(labels_fit("_,at=", "_"));
        assert!(labels_fit("_,at=", "_,at"));
        assert!(!labels_fit("_,at=", "_,to"));
        // A variadic one takes the unlabeled ones after its first.
        assert!(labels_fit("_*,separator=", "_,_,_"));
        assert!(labels_fit("_*,separator=", "_,_,separator"));
        // A trailing closure fills the parameter that takes a function.
        assert!(labels_fit("count=,body^", "{}"));
        assert!(labels_fit("count=,body^", "count,{}"));
        assert!(!labels_fit("count", "{}, {}"));
        // Labeled trailing closures after the first.
        assert!(labels_fit("success^,failure^", "{},failure"));
        assert!(labels_fit("", ""));
        assert!(!labels_fit("", "_"));
    }

    #[test]
    fn a_manifests_targets_and_the_module_a_file_is_in() {
        let manifest = r#"
// swift-tools-version:5.9
import PackageDescription
let package = Package(
    name: "Shop",
    products: [
        .library(name: "ShopLib", targets: ["ShopLib"]),
        .executable(name: "shop", targets: ["ShopCLI"]),
    ],
    targets: [
        .target(name: "ShopLib", dependencies: [.target(name: "Core")], path: "Source"),
        .target(name: "Core"),
        .executableTarget(name: "ShopCLI", dependencies: ["ShopLib"]),
        .testTarget(name: "ShopLibTests", dependencies: ["ShopLib"], path: "Tests"),
    ]
)
"#;
        let targets = package_targets(manifest);
        let names: Vec<(&str, TargetKind, Option<&str>, Option<&str>)> = targets
            .iter()
            .map(|t| {
                (
                    t.name.as_str(),
                    t.kind,
                    t.path.as_deref(),
                    t.product.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            names,
            vec![
                ("Core", TargetKind::Library, None, None),
                ("ShopCLI", TargetKind::Executable, None, Some("shop")),
                ("ShopLib", TargetKind::Library, Some("Source"), None),
                ("ShopLibTests", TargetKind::Test, Some("Tests"), None),
            ]
        );
        for t in &targets {
            assert_eq!(&Target::decode(&t.name, &t.encode()), t);
        }
        let dir = Path::new("/p");
        let manifests = [(dir, targets.as_slice())];
        let module =
            |rel: &str| module_of(&dir.join(rel), manifests.iter().copied()).map(|(_, m)| m);
        assert_eq!(module("Source/Core/Cart.swift").as_deref(), Some("ShopLib"));
        assert_eq!(module("Sources/Core/Money.swift").as_deref(), Some("Core"));
        assert_eq!(
            module("Sources/ShopCLI/main.swift").as_deref(),
            Some("ShopCLI")
        );
        assert_eq!(
            module("Tests/CartTests.swift").as_deref(),
            Some("ShopLibTests")
        );
        assert_eq!(module("Package.swift").as_deref(), Some("Package.swift"));
        // No target's: SwiftPM's own folders, else the package's.
        assert_eq!(module("Sources/Other/x.swift").as_deref(), Some("Other"));
        assert_eq!(module("Scripts/x.swift").as_deref(), Some(""));
        assert_eq!(
            module_of(Path::new("/q/a.swift"), manifests.iter().copied()),
            None
        );
    }

    #[test]
    fn swift_markup_reads_as_markdown() {
        let doc = "Adds `item` to the cart.\n\nSee ``Cart/total()``.\n\n- Parameters:\n  - item: What to add.\n  - count: How many,\n    at least one.\n- Returns: The new total.\n- Throws: `ShopError.closed`\n- Note: Not thread-safe.\n\n```swift\n- Returns: not a callout\n```";
        let shown = doc_markdown(doc);
        assert_eq!(
            shown,
            "Adds `item` to the cart.\n\nSee `Cart/total()`.\n\n```swift\n- Returns: not a callout\n```\n\n**Parameters**\n\n- `item`: What to add.\n- `count`: How many, at least one.\n\n**Returns**\n\nThe new total.\n\n**Throws**\n\n`ShopError.closed`\n\n**Note**\n\nNot thread-safe."
        );
        assert_eq!(
            doc_markdown("Sums.\n- Parameter a: The first.\n- parameter b: The second."),
            "Sums.\n\n**Parameters**\n\n- `a`: The first.\n- `b`: The second."
        );
        // A list that only looks like callouts stays a list.
        assert_eq!(doc_markdown("- one: two\n- three"), "- one: two\n- three");
    }

    #[test]
    fn if_conditions_of_the_platform_are_decided_and_the_rest_left() {
        let src = "#if os(macOS)\nmac()\n#elseif os(Linux)\nlinux()\n#else\nother()\n#endif\n#if DEBUG\ndebug()\n#endif\n#if !arch(arm64) && canImport(Darwin)\nintel()\n#endif\n#if os(iOS) || os(Linux)\nphone()\n#endif\n";
        let mut on_mac: Vec<usize> = inactive_lines(src, "macos", "aarch64")
            .into_iter()
            .collect();
        on_mac.sort();
        assert_eq!(on_mac, vec![3, 5, 11, 14]);
        let mut on_linux: Vec<usize> = inactive_lines(src, "linux", "x86_64").into_iter().collect();
        on_linux.sort();
        assert_eq!(on_linux, vec![1, 5]);
    }

    #[test]
    fn tests_are_marked_by_attribute_or_by_xctest() {
        let src = "import Testing\n@Suite struct S {\n  @Test(\"adds\",\n        arguments: [1, 2])\n  func adds(n: Int) {}\n  @Test func plain() {}\n  func helper() {}\n  @MainActor\n  @Test\n  func late() {}\n}\n";
        let lines: Vec<&str> = src.lines().collect();
        assert!(is_test(&lines, 4, "adds"));
        assert!(is_test(&lines, 5, "plain"));
        assert!(!is_test(&lines, 6, "helper"));
        assert!(is_test(&lines, 9, "late"));
        let xc = "import XCTest\nfinal class T: XCTestCase {\n  func testAdd() throws {}\n  func testWith(x: Int) {}\n}\n";
        let lines: Vec<&str> = xc.lines().collect();
        assert!(is_test(&lines, 2, "testAdd"));
        assert!(!is_test(&lines, 3, "testWith"));
        let no_xc = ["func testAdd() {}"];
        assert!(!is_test(&no_xc, 0, "testAdd"));
    }

    #[test]
    fn public_api_of_a_library_and_of_an_app() {
        // A library: what says `public` or `open`.
        assert!(is_public("public func f()", "function", None, true));
        assert!(is_public("open class C", "class", None, true));
        assert!(!is_public("func f()", "function", None, true));
        assert!(!is_public("internal func f()", "function", None, true));
        // A public protocol's requirements; a public enum's cases.
        assert!(is_public(
            "func price() -> Int",
            "method",
            Some(("interface", "public protocol P", true)),
            true
        ));
        assert!(is_public(
            "case food",
            "variant",
            Some(("enum", "public enum K", true)),
            true
        ));
        assert!(is_public(
            "func f()",
            "method",
            Some(("impl", "public extension C", true)),
            true
        ));
        assert!(!is_public(
            "func f()",
            "method",
            Some(("impl", "extension C", true)),
            true
        ));
        assert!(!is_public(
            "public func f()",
            "method",
            Some(("class", "class C", false)),
            true
        ));
        // An app: what is not private.
        assert!(is_public("func f()", "function", None, false));
        assert!(!is_public("private func f()", "function", None, false));
        assert!(!is_public("fileprivate func f()", "function", None, false));
        assert!(is_public(
            "private(set) var x: Int",
            "property",
            Some(("class", "class C", true)),
            false
        ));
    }
}
