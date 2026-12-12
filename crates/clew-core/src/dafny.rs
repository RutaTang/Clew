//! Dafny as the project graphs read it: who calls what, read off the
//! tree, and what each file says of its modules, classes and fields.
//!
//! A Dafny name is looked up in its class, then in the module around it
//! and the modules around that, then in what those modules open (`import
//! opened M`) or refine — never by the file it is in. So each call site
//! here says how its callee was written (`F(x)`, `this.F(x)`, `c.F(x)` on
//! a value of a type said, `M.F(x)` by a path of names), and each
//! definition which module and class it is in; the graph links the two
//! once every file is read ([`crate::projectcalls`]).

use std::collections::{HashMap, HashSet};

use std::cell::RefCell;
use tree_sitter::Node;

use crate::outline::Located;
use crate::projectcalls::{CallSite, RETURNED, Receiver, THROUGH};

/// Separates a module's path from the class a member is in, in
/// [`crate::projectcalls::FileContext::namespaces`]: `Shop.Orders#Cart`
/// for a member of `class Cart` in `module Shop.Orders`, `Shop.Orders` for
/// a function of the module itself.
pub const MEMBER: char = '#';

/// Separates the module that says an import from what it says
/// ([`Context::opened`], [`Context::names`]): `Shop>Util.Math`. Empty
/// before it at a file's top level.
pub const SAYS: char = '>';

/// The name an anonymous constructor has in the outline: `constructor(…)`
/// in a class, called as `new Cart(…)`.
pub const CONSTRUCTOR: &str = "constructor";

/// The wrappers the grammar puts around every expression, one per level of
/// precedence: a lone name is ten nodes deep.
const CHAIN: &[&str] = &[
    "equiv_expression",
    "implies_explies_expression",
    "implies_expression",
    "explies_expression",
    "logical_expression",
    "relational_expression",
    "shift_term",
    "term",
    "factor",
    "bitvector_factor",
    "as_expression",
    "unary_expression",
    "primary_expression",
    "parenthesized_expression",
];

/// What declares a callable.
const FN_KINDS: &[&str] = &[
    "method_decl",
    "function_decl",
    "constructor_decl",
    "iterator_decl",
];

/// What declares a type with members of its own.
const TYPE_KINDS: &[&str] = &[
    "class_decl",
    "trait_decl",
    "datatype_decl",
    "newtype_decl",
    "synonym_type_decl",
];

fn text<'a>(node: Node, src: &'a str) -> &'a str {
    src.get(node.byte_range()).unwrap_or("")
}

/// `node` past the wrappers that hold it alone.
fn unwrap(mut node: Node) -> Node {
    loop {
        if !CHAIN.contains(&node.kind()) {
            return node;
        }
        // (In parentheses: the one expression between them.)
        let inner = match node.named_child_count() {
            1 => node.named_child(0),
            _ => None,
        };
        let alone = inner.is_some_and(|_| {
            let mut cursor = node.walk();
            node.children(&mut cursor)
                .all(|c| c.is_named() || matches!(c.kind(), "(" | ")"))
        });
        match inner {
            Some(inner) if alone => node = inner,
            _ => return node,
        }
    }
}

/// What a call's first child calls. The grammar reads a call after an
/// operator as the whole expression's — `a + F(x)` as `(a + F)(x)` — so the
/// callee is the last operand at every level of the chain.
fn callee_of(mut node: Node) -> Node {
    while CHAIN.contains(&node.kind()) {
        let mut cursor = node.walk();
        match node.named_children(&mut cursor).last() {
            Some(last) => node = last,
            None => break,
        }
    }
    node
}

/// A module's name as its declaration writes it, without spaces.
fn module_name(decl: Node, src: &str) -> Option<String> {
    let name: String = text(decl.child_by_field_name("name")?, src)
        .split_whitespace()
        .collect();
    (!name.is_empty()).then_some(name)
}

/// The path of the modules around `node`, outermost first: `Shop.Orders`
/// in `module Shop { module Orders { … } }` and in `module Shop.Orders`.
/// Empty at the top level.
pub fn module_of(node: Node, src: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut top = node;
    let mut cur = node.parent();
    while let Some(n) = cur {
        if n.kind() == "module_definition"
            && let Some(name) = module_name(n, src)
        {
            parts.push(name);
        }
        top = n;
        cur = n.parent();
    }
    // (Where the grammar gave up on part of the file, what follows it is
    // read as no module's: by the text, then.)
    if parts.is_empty() && top.has_error() {
        return modules_by_text(src, node.start_position().row);
    }
    parts.reverse();
    parts.join(".")
}

/// The modules around the line `row` by the text alone: each `module`
/// line above it that what follows is indented under, outermost first.
fn modules_by_text(src: &str, row: usize) -> String {
    let lines: Vec<&str> = src.lines().take(row + 1).collect();
    let indent = |line: &str| line.len() - line.trim_start().len();
    let Some(mut within) = lines.last().map(|line| indent(line)) else {
        return String::new();
    };
    let mut parts: Vec<String> = Vec::new();
    for line in lines.iter().rev().skip(1) {
        if within == 0 {
            break;
        }
        let said = line.trim_start();
        if said.is_empty() || said.starts_with("//") || indent(line) >= within {
            continue;
        }
        within = indent(line);
        if let Some(name) = module_header(said) {
            parts.push(name);
        }
    }
    parts.reverse();
    parts.join(".")
}

/// The module a line declares (`abstract module {:options "…"} A.B {`),
/// by its name.
fn module_header(line: &str) -> Option<String> {
    let line = line.strip_prefix("abstract").map_or(line, str::trim_start);
    let mut rest = line.strip_prefix("module")?;
    if !rest.starts_with([' ', '\t', '{']) {
        return None;
    }
    rest = rest.trim_start();
    while rest.starts_with("{:") {
        rest = rest[rest.find('}')? + 1..].trim_start();
    }
    let name: String = rest
        .chars()
        .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '\'' | '?'))
        .collect();
    (!name.is_empty()).then_some(name)
}

/// The module around the module `path` names: empty for a top-level
/// module's, `None` past the top level.
pub fn outer(path: &str) -> Option<&str> {
    (!path.is_empty()).then(|| path.rsplit_once('.').map_or("", |(outer, _)| outer))
}

/// A project's Dafny modules, as its files say them ([`Context`]): which
/// there are, what each opens or refines, and the names each one's
/// imports give modules — what a name is looked up through.
#[derive(Debug, Default)]
pub struct Modules<'a> {
    /// Every module's path, and each path around one.
    modules: HashSet<&'a str>,
    /// What each module opens as written, a refined one after [`SAYS`].
    opened: HashMap<&'a str, Vec<&'a str>>,
    /// The module each name of a module's imports stands for, as written.
    names: HashMap<(&'a str, &'a str), &'a str>,
    /// What each name was found to stand for in a module ([`Self::named`]),
    /// read once: `None` while it is being read, and where it is nothing.
    found: RefCell<HashMap<(String, String), Option<String>>>,
}

/// Most names followed from one to the next before a path is given up:
/// an import naming an import's name, a module refining a module.
const MAX_HOPS: usize = 8;

impl<'a> Modules<'a> {
    /// Of each file's callables' places ([`Context::places`]), what its
    /// modules open ([`Context::opened`]) and name ([`Context::names`]).
    pub fn of(
        places: impl Iterator<Item = &'a str>,
        opened: impl Iterator<Item = &'a str>,
        names: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Modules<'a> {
        let mut out = Modules::default();
        let declare = |modules: &mut HashSet<&'a str>, module: &'a str| {
            modules.extend(module.match_indices('.').map(|(at, _)| &module[..at]));
            if !module.is_empty() {
                modules.insert(module);
            }
        };
        for place in places {
            declare(&mut out.modules, place.split(MEMBER).next().unwrap_or(""));
        }
        // (A module of no callable — one that only refines or imports —
        // is one all the same.)
        for said in opened {
            if let Some((module, target)) = said.split_once(SAYS) {
                declare(&mut out.modules, module);
                out.opened.entry(module).or_default().push(target);
            }
        }
        for (said, target) in names {
            if let Some((module, name)) = said.split_once(SAYS) {
                declare(&mut out.modules, module);
                out.names.insert((module, name), target);
            }
        }
        out
    }

    /// The module `target` names where `from` writes it: looked up in
    /// `from`, then in each module around it — or, declared under modules
    /// the name leaves out, the one module of the project that ends in it.
    fn lexical(&self, target: &str, from: &str) -> Option<String> {
        let mut scope = Some(from);
        while let Some(within) = scope {
            let full = match within.is_empty() {
                true => target.to_string(),
                false => format!("{within}.{target}"),
            };
            if self.modules.contains(full.as_str()) {
                return Some(full);
            }
            scope = outer(within);
        }
        let ending = format!(".{target}");
        let mut found = self.modules.iter().filter(|m| m.ends_with(&ending));
        let first = found.next()?;
        found.next().is_none().then(|| first.to_string())
    }

    /// The module a path of names is, written in `from`: its first name
    /// one an import of `from` gives a module (or of a module `from`
    /// refines, or of one around it), or a module's own; each name after
    /// it a module in the one before, or a name that one's imports give
    /// (`Large.Small` after `import Large = Uint16Seq`, where `Uint16Seq`
    /// has `import Small = Uint8Seq`).
    pub fn path(&self, path: &str, from: &str) -> Option<String> {
        self.path_within(path, from, 0)
    }

    fn path_within(&self, path: &str, from: &str, hops: usize) -> Option<String> {
        if hops > MAX_HOPS {
            return None;
        }
        let (first, rest) = match path.split_once('.') {
            Some((first, rest)) => (first, Some(rest)),
            None => (path, None),
        };
        let mut base = None;
        let mut scope = Some(from);
        while let Some(within) = scope {
            base = self.named(within, first, hops);
            if base.is_some() {
                break;
            }
            let full = match within.is_empty() {
                true => first.to_string(),
                false => format!("{within}.{first}"),
            };
            if self.modules.contains(full.as_str()) {
                base = Some(full);
                break;
            }
            scope = outer(within);
        }
        let Some(mut base) = base else {
            return self.lexical(path, from);
        };
        for name in rest.into_iter().flat_map(|rest| rest.split('.')) {
            let inner = format!("{base}.{name}");
            base = match self.modules.contains(inner.as_str()) {
                true => inner,
                false => self.named(&base, name, hops)?,
            };
        }
        Some(base)
    }

    /// The module the name `name` stands for in `module`: what an import
    /// of the module binds it to, or an import of a module it refines —
    /// or of a module it opens, whose names are read bare (`Small` in a
    /// module that has `import opened Large` where `Large` has `import
    /// Small = …`).
    fn named(&self, module: &str, name: &str, hops: usize) -> Option<String> {
        let key = (module.to_string(), name.to_string());
        if let Some(found) = self.found.borrow().get(&key) {
            return found.clone();
        }
        // (A name read through itself is nothing.)
        self.found.borrow_mut().insert(key.clone(), None);
        let found = self.own_name(module, name, hops).or_else(|| {
            let own = format!("{module}.{name}");
            if self.modules.contains(own.as_str()) {
                return None;
            }
            let bases = self.refined_within(module, hops + 1);
            std::iter::once(module.to_string())
                .chain(bases)
                .flat_map(|holder| {
                    let opened = self.opened.get(holder.as_str()).into_iter().flatten();
                    opened
                        .filter(|target| !target.starts_with(SAYS))
                        .filter_map(|target| self.path_within(target, &holder, hops + 1))
                        .collect::<Vec<String>>()
                })
                .find_map(|opened| {
                    let inner = format!("{opened}.{name}");
                    match self.modules.contains(inner.as_str()) {
                        true => Some(inner),
                        false => self.own_name(&opened, name, hops + 1),
                    }
                })
        });
        self.found.borrow_mut().insert(key, found.clone());
        found
    }

    /// What an import of `module`, or of a module it refines, binds
    /// `name` to.
    fn own_name(&self, module: &str, name: &str, hops: usize) -> Option<String> {
        let mut holders = vec![module.to_string()];
        holders.extend(self.refined_within(module, hops + 1));
        holders.iter().find_map(|holder| {
            let target = *self.names.get(&(holder.as_str(), name))?;
            // (`import Seq` binds `Seq` to the module `Seq`: no name to
            // read it through again.)
            match target.split('.').next() == Some(name) {
                true => {
                    let found = self.lexical(target.split('.').next()?, holder)?;
                    match target.split_once('.') {
                        Some((_, rest)) => {
                            let full = format!("{found}.{rest}");
                            self.modules.contains(full.as_str()).then_some(full)
                        }
                        None => Some(found),
                    }
                }
                false => self.path_within(target, holder, hops + 1),
            }
        })
    }

    /// The modules `module` refines, nearest first: the one it says, the
    /// one that one refines, and so on — whose declarations are its own.
    pub fn refined(&self, module: &str) -> Vec<String> {
        self.refined_within(module, 0)
    }

    fn refined_within(&self, module: &str, hops: usize) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut at = module.to_string();
        for hop in hops..MAX_HOPS {
            let base = self
                .opened
                .get(at.as_str())
                .into_iter()
                .flatten()
                .find_map(|target| target.strip_prefix(SAYS));
            // (A module refined is looked up from where the refining one
            // is declared.)
            let found = base.and_then(|base| {
                let around = outer(&at).unwrap_or("");
                self.lexical_path(base, around, hop + 1)
            });
            match found {
                Some(found) if found != module && !out.contains(&found) => {
                    out.push(found.clone());
                    at = found;
                }
                _ => break,
            }
        }
        out
    }

    /// A refined module's path, which a name of an import around may
    /// begin (`refines Str.Parametric` after `import Utils.Str`).
    fn lexical_path(&self, path: &str, from: &str, hops: usize) -> Option<String> {
        if hops > MAX_HOPS {
            return None;
        }
        // (Read with no look at what `from` itself refines: it is `from`
        // whose refinement is being read.)
        let first = path.split('.').next()?;
        let mut scope = Some(from);
        while let Some(within) = scope {
            if let Some(target) = self.names.get(&(within, first)).copied()
                && target.split('.').next() != Some(first)
            {
                let base = self.lexical_path(target, within, hops + 1)?;
                return match path.split_once('.') {
                    Some((_, rest)) => {
                        let full = format!("{base}.{rest}");
                        self.modules.contains(full.as_str()).then_some(full)
                    }
                    None => Some(base),
                };
            }
            scope = outer(within);
        }
        self.lexical(path, from)
    }

    /// The modules whose functions `module` calls by a bare name beside
    /// its own: those it refines — theirs are its own — and those it, or
    /// one it refines, opens, each with the ones that one refines.
    pub fn opens(&self, module: &str) -> Vec<String> {
        let bases = self.refined(module);
        let mut out = bases.clone();
        for holder in std::iter::once(module.to_string()).chain(bases) {
            let opened = self.opened.get(holder.as_str()).into_iter().flatten();
            for target in opened.filter(|target| !target.starts_with(SAYS)) {
                let Some(found) = self.path(target, &holder) else {
                    continue;
                };
                for module in std::iter::once(found.clone()).chain(self.refined(&found)) {
                    if out.len() < 64 && !out.contains(&module) {
                        out.push(module);
                    }
                }
            }
        }
        out
    }
}

/// The class, trait or datatype `node` is a member of, by its name.
pub fn class_of(node: Node, src: &str) -> Option<String> {
    let mut cur = node.parent();
    while let Some(n) = cur {
        if TYPE_KINDS.contains(&n.kind()) {
            return n
                .child_by_field_name("name")
                .map(|name| text(name, src).to_string());
        }
        if n.kind() == "module_definition" {
            return None;
        }
        cur = n.parent();
    }
    None
}

/// What a definition at `node` (any node inside its declaration) belongs
/// to: its class, or else the module it is in by its path — a module's
/// functions are called through the module's name as a class's are through
/// the class's.
pub fn owner_of(node: Node, src: &str) -> Option<String> {
    let mut cur = Some(node);
    while let Some(n) = cur {
        if FN_KINDS.contains(&n.kind()) {
            return class_of(n, src).or_else(|| {
                let module = module_of(n, src);
                (!module.is_empty()).then_some(module)
            });
        }
        cur = n.parent();
    }
    None
}

/// The declaration a callable of the outline stands for.
fn declaration_of<'t>(root: Node<'t>, l: &Located) -> Option<Node<'t>> {
    let at = l.signature_end.saturating_sub(1).max(l.declaration.0);
    let mut cur = root.descendant_for_byte_range(at, at);
    while let Some(n) = cur {
        if FN_KINDS.contains(&n.kind()) {
            return Some(n);
        }
        cur = n.parent();
    }
    None
}

/// The name a type is written by, where it names one of the project's:
/// `Cart` of `Cart`, `Cart?`, `Shop.Cart` and `Cart<T>` — none of `int`,
/// `seq<Cart>` or a function's type.
fn type_name(ty: Node, src: &str) -> Option<String> {
    if ty.kind() != "named_type" {
        return None;
    }
    let mut cursor = ty.walk();
    let path = ty
        .named_children(&mut cursor)
        .find(|c| c.kind() == "qualified_name")?;
    let mut cursor = path.walk();
    let last = path
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "identifier")
        .last()?;
    let name = text(last, src).trim_end_matches('?');
    (!name.is_empty()).then(|| name.to_string())
}

/// Whether a node writes a type.
fn is_type(node: Node) -> bool {
    node.kind().ends_with("_type")
}

/// The type a declaration's name is given (`c: Cart`), the first type
/// among its children.
fn declared_type(decl: Node, src: &str) -> Option<String> {
    let mut cursor = decl.walk();
    decl.named_children(&mut cursor)
        .find(|c| is_type(*c))
        .and_then(|ty| type_name(ty, src))
}

/// What a file says for the graph, beyond its calls.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Context {
    /// Each callable's module, and its class where it is a member, by its
    /// definition line ([`MEMBER`]).
    pub places: Vec<(usize, String)>,
    /// What each module opens, as `Module>Target` ([`SAYS`]), the target
    /// as written: `import opened M`, and the module it refines or
    /// replaces, `Module>>Target` — whose own declarations, and what it
    /// opens in turn, the refining module has too.
    pub opened: Vec<String>,
    /// Each name a module's imports give a module: `Shop>Math` to
    /// `Util.Math` for `import Util.Math` and `import Math = Util.Math`
    /// in `module Shop`.
    pub names: Vec<(String, String)>,
    /// Each field's type, by its class: a class's `var` and `const`, a
    /// datatype constructor's named arguments, a module's constants (by
    /// the module's path).
    pub fields: Vec<(String, String, String)>,
    /// What each callable returns, by its definition line: a function's
    /// result, a method's one out-parameter.
    pub returns: Vec<(usize, String)>,
    /// Each type that is another by a new name: `type Money = Amount`, a
    /// subset type's `type Even = n: Amount | …`.
    pub aliases: Vec<(String, String)>,
}

/// Read what `src` says for the graph ([`Context`]).
pub fn context(src: &str, symbols: &[Located]) -> Context {
    let Some(tree) = crate::highlight::parse(src, crate::highlight::Lang::Dafny) else {
        return Context::default();
    };
    let root = tree.root_node();
    let mut out = Context::default();
    for l in symbols
        .iter()
        .filter(|l| crate::outline::is_callable(&l.symbol.kind))
    {
        let Some(decl) = declaration_of(root, l) else {
            continue;
        };
        let module = module_of(decl, src);
        let place = match class_of(decl, src) {
            Some(class) => format!("{module}{MEMBER}{class}"),
            None => module,
        };
        out.places.push((l.symbol.line, place));
        if let Some(ty) = returned(decl, src) {
            out.returns.push((l.symbol.line, ty));
        }
    }
    // Each datatype constructor's datatype, where the file has one of the
    // name: what a constant with no type said is, built by it.
    let built_by: HashMap<String, Option<String>> = {
        let mut out: HashMap<String, Option<String>> = HashMap::new();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if node.kind() == "datatype_ctor"
                && let Some(name) = node.child_by_field_name("name")
                && let Some(owner) = node.parent().and_then(|p| p.child_by_field_name("name"))
            {
                let owner = text(owner, src).to_string();
                out.entry(text(name, src).to_string())
                    .and_modify(|seen| {
                        if seen.as_deref() != Some(owner.as_str()) {
                            *seen = None;
                        }
                    })
                    .or_insert(Some(owner));
            }
            let mut cursor = node.walk();
            stack.extend(node.named_children(&mut cursor));
        }
        out
    };
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "module_definition" => {
                let outer = module_of(node, src);
                if let Some(name) = module_name(node, src) {
                    let full = match outer.is_empty() {
                        true => name,
                        false => format!("{outer}.{name}"),
                    };
                    let mut cursor = node.walk();
                    let base = node
                        .named_children(&mut cursor)
                        .find(|c| matches!(c.kind(), "refines_clause" | "replaces_clause"))
                        .and_then(|c| c.named_child(0));
                    if let Some(base) = base {
                        let base: String = text(base, src).split_whitespace().collect();
                        out.opened.push(format!("{full}{SAYS}{SAYS}{base}"));
                    }
                }
            }
            "module_import" => {
                let module = module_of(node, src);
                let mut cursor = node.walk();
                let target = node
                    .named_children(&mut cursor)
                    .find(|c| c.kind() == "qualified_name")
                    .map(|c| text(c, src).split_whitespace().collect::<String>());
                if let Some(target) = target.filter(|t| !t.is_empty()) {
                    let name = match node.child_by_field_name("name") {
                        Some(name) => text(name, src).to_string(),
                        None => target.rsplit('.').next().unwrap_or(&target).to_string(),
                    };
                    let mut cursor = node.walk();
                    if node.children(&mut cursor).any(|c| c.kind() == "opened") {
                        out.opened.push(format!("{module}{SAYS}{target}"));
                    }
                    out.names.push((format!("{module}{SAYS}{name}"), target));
                }
            }
            "field_decl" | "constant_field_decl" | "datatype_formal" => {
                let owner = class_of(node, src).or_else(|| {
                    let module = module_of(node, src);
                    (node.kind() == "constant_field_decl" && !module.is_empty()).then_some(module)
                });
                // (`const zero := DirEnt(0, 0)`: the datatype built.)
                let ty = declared_type(node, src).or_else(|| {
                    let mut cursor = node.walk();
                    let value = node
                        .named_children(&mut cursor)
                        .filter(|c| {
                            Some(c.id()) != node.child_by_field_name("name").map(|n| n.id())
                        })
                        .find(|c| !is_type(*c) && c.kind() != "attribute")?;
                    let value = unwrap(value);
                    let built = match is_call(value) {
                        true => bare_name(unwrap(value.child(0)?), src)?,
                        false => bare_name(value, src)?,
                    };
                    built_by.get(&built)?.clone()
                });
                if let (Some(owner), Some(name), Some(ty)) =
                    (owner, node.child_by_field_name("name"), ty)
                {
                    out.fields.push((owner, text(name, src).to_string(), ty));
                }
            }
            "synonym_type_decl" => {
                if let (Some(name), Some(ty)) =
                    (node.child_by_field_name("name"), declared_type(node, src))
                {
                    out.aliases.push((text(name, src).to_string(), ty));
                }
            }
            _ => {}
        }
        // (A function's body declares nothing the graph reads here.)
        if matches!(node.kind(), "block_statement" | "function_body") {
            continue;
        }
        // (In source order.)
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        stack.extend(children.into_iter().rev());
    }
    out
}

/// What a callable returns, where it says one type of the project's: a
/// function's result (`: Cart`, `: (c: Cart)`), a method's one
/// out-parameter (`returns (c: Cart)`).
fn returned(decl: Node, src: &str) -> Option<String> {
    let mut cursor = decl.walk();
    let children: Vec<Node> = decl.named_children(&mut cursor).collect();
    match decl.kind() {
        "function_decl" => children
            .iter()
            .find(|c| is_type(**c))
            .and_then(|ty| type_name(*ty, src)),
        "method_decl" => {
            let mut lists = children.iter().filter(|c| c.kind() == "formals");
            let out = lists.nth(1)?;
            let mut cursor = out.walk();
            let mut formals = out
                .named_children(&mut cursor)
                .filter(|c| c.kind() == "formal");
            let only = formals.next()?;
            formals.next().is_none().then(|| declared_type(only, src))?
        }
        _ => None,
    }
}

/// What a name of a callable's own is bound to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Bound {
    /// A value of a type said (`c: Cart`) — exactly it where built there
    /// (`var c := new Cart(…)`).
    Typed(String, bool),
    /// What a function gives (`var c := Find(id)`), by its name.
    Result(String),
    /// A value of no type read.
    Unknown,
}

/// The names a callable binds: its parameters and results, its locals,
/// what its quantifiers, lambdas and patterns name.
fn bound_in(decl: Node, src: &str, modules: &HashSet<String>) -> HashMap<String, Bound> {
    let mut out: HashMap<String, Bound> = HashMap::new();
    let mut bind = |name: &str, bound: Bound| {
        if name.is_empty() || name == "_" {
            return;
        }
        match out.get(name) {
            // (Bound twice to different things: which, the place would say.)
            Some(seen) if *seen != bound => {
                out.insert(name.to_string(), Bound::Unknown);
            }
            Some(_) => {}
            None => {
                out.insert(name.to_string(), bound);
            }
        }
    };
    let typed = |node: Node| match declared_type(node, src) {
        Some(ty) => Bound::Typed(ty, false),
        None => Bound::Unknown,
    };
    let mut stack = vec![decl];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "formal" | "quantifier_var" => {
                let name = node.child_by_field_name("name").or_else(|| {
                    let mut cursor = node.walk();
                    node.named_children(&mut cursor)
                        .find(|c| c.kind() == "identifier")
                });
                if let Some(name) = name {
                    bind(text(name, src), typed(node));
                }
            }
            // A function's named result (`: (total: Money)`): the name
            // that is not the function's own, before the result's type.
            "function_decl" => {
                let own = node.child_by_field_name("name").map(|n| n.id());
                let mut cursor = node.walk();
                let children: Vec<Node> = node.named_children(&mut cursor).collect();
                for (i, child) in children.iter().enumerate() {
                    if child.kind() == "identifier" && Some(child.id()) != own {
                        let ty = children
                            .get(i + 1)
                            .filter(|next| is_type(**next))
                            .and_then(|ty| type_name(*ty, src));
                        bind(
                            text(*child, src),
                            ty.map_or(Bound::Unknown, |ty| Bound::Typed(ty, false)),
                        );
                    }
                }
            }
            // `var total := Sum(lines); …` in an expression: the name its
            // pattern gives, of the type said or of what the value's
            // function returns.
            "let_expression" | "fn_let_expression" => {
                let mut cursor = node.walk();
                let children: Vec<Node> = node.named_children(&mut cursor).collect();
                let patterns: Vec<Node> = children
                    .iter()
                    .copied()
                    .take_while(|c| c.kind() == "case_pattern")
                    .collect();
                if let [pattern] = patterns.as_slice() {
                    let mut cursor = pattern.walk();
                    let parts: Vec<Node> = pattern.named_children(&mut cursor).collect();
                    if let Some(name) = parts.first().filter(|n| n.kind() == "identifier")
                        && parts.iter().all(|c| c.kind() != "case_pattern")
                    {
                        let said = parts.iter().find(|c| is_type(**c));
                        let bound = match said.and_then(|ty| type_name(*ty, src)) {
                            Some(ty) => Bound::Typed(ty, false),
                            None => children
                                .get(1)
                                .map(|value| unwrap(*value))
                                .filter(|value| is_call(*value))
                                .and_then(|value| value.child(0).map(unwrap))
                                .and_then(|callee| bare_name(callee, src))
                                .map_or(Bound::Unknown, Bound::Result),
                        };
                        bind(text(*name, src), bound);
                    }
                }
            }
            "case_pattern" => {
                // (A pattern's names — a tuple's, a constructor's
                // arguments' — are values of no type read. A `var`'s one
                // name is bound above, with its value.)
                let mut cursor = node.walk();
                let children: Vec<Node> = node.named_children(&mut cursor).collect();
                let alone = children.iter().all(|c| c.kind() != "case_pattern")
                    && node.parent().is_some_and(|p| {
                        let mut cursor = p.walk();
                        matches!(p.kind(), "let_expression" | "fn_let_expression")
                            && p.named_children(&mut cursor)
                                .filter(|c| c.kind() == "case_pattern")
                                .count()
                                == 1
                    });
                if !alone {
                    for name in children.iter().filter(|c| c.kind() == "identifier") {
                        bind(text(*name, src), Bound::Unknown);
                    }
                }
            }
            "id_pattern" | "if_statement" | "while_statement" => {
                // (A pattern's name; `if x :| …` binds its own.)
                let mut cursor = node.walk();
                for name in node
                    .named_children(&mut cursor)
                    .filter(|c| c.kind() == "identifier")
                {
                    bind(text(name, src), Bound::Unknown);
                }
            }
            "var_decl_statement" => {
                let mut cursor = node.walk();
                let children: Vec<Node> = node.named_children(&mut cursor).collect();
                let values: Vec<Node> = children
                    .iter()
                    .copied()
                    .filter(|c| c.kind() == "rhs")
                    .collect();
                let names = children.iter().filter(|c| c.kind() == "local_var_decl");
                let several = names.clone().count();
                for (i, local) in names.enumerate() {
                    let Some(name) = local.child_by_field_name("name") else {
                        continue;
                    };
                    let bound = match declared_type(*local, src) {
                        Some(ty) => Bound::Typed(ty, false),
                        // (As many values as names: each its own — one
                        // call may give several.)
                        None if values.len() == several => values
                            .get(i)
                            .map_or(Bound::Unknown, |value| value_of(*value, src, modules)),
                        None => Bound::Unknown,
                    };
                    bind(text(name, src), bound);
                }
            }
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            // (A function nested in a class nested here is its own.)
            if !TYPE_KINDS.contains(&child.kind()) {
                stack.push(child);
            }
        }
    }
    out
}

/// What a declaration's value says the name is: built (`new Cart(…)`), or
/// a function's result (`Find(id)`).
fn value_of(rhs: Node, src: &str, modules: &HashSet<String>) -> Bound {
    if let Some((ty, _)) = built(rhs, src, modules) {
        return Bound::Typed(ty, true);
    }
    let Some(value) = rhs.named_child(0).map(unwrap) else {
        return Bound::Unknown;
    };
    if rhs.named_child_count() == 1
        && is_call(value)
        && let Some(callee) = value.child(0).map(unwrap)
        && let Some(name) = bare_name(callee, src)
    {
        return Bound::Result(name);
    }
    Bound::Unknown
}

/// The class a `new` builds and the constructor it names: `Cart` and
/// `Init` of `new Cart.Init(…)`, `Cart` and none of `new Cart(…)` and of
/// `new Cart`. `None` for an array's (`new int[8]`).
///
/// The grammar reads the last name before the arguments as a
/// constructor's whatever it is, so a class named through its module
/// (`new Model.Cart(…)`) comes as the "class" `Model` and the
/// "constructor" `Cart`: where what stands before that name is a path of
/// the file's `modules`, the name is the class.
fn built(rhs: Node, src: &str, modules: &HashSet<String>) -> Option<(String, Option<String>)> {
    let mut cursor = rhs.walk();
    let children: Vec<Node> = rhs.children(&mut cursor).collect();
    if children.first()?.kind() != "new" || children.iter().any(|c| c.kind() == "[") {
        return None;
    }
    let ty = children.iter().find(|c| is_type(**c))?;
    let class = type_name(*ty, src)?;
    let named = children
        .iter()
        .skip_while(|c| c.id() != ty.id())
        .skip(1)
        .take_while(|c| c.kind() != "(")
        .find(|c| c.kind() == "identifier")
        .map(|c| text(*c, src).to_string());
    if let Some(name) = &named {
        let path: String = text(*ty, src).split_whitespace().collect();
        let path = path.split('<').next().unwrap_or("");
        let first = path.split('.').next().unwrap_or("");
        let last = path.rsplit('.').next().unwrap_or("");
        if modules.contains(first) && (first == path || modules.contains(last)) {
            return Some((name.clone(), None));
        }
    }
    Some((class, named))
}

/// Whether a `suffix_expression` (or the grammar's `call_expression`)
/// calls what it begins with: an argument list follows it.
fn is_call(node: Node) -> bool {
    match node.kind() {
        "call_expression" => true,
        "suffix_expression" => {
            let mut cursor = node.walk();
            node.children(&mut cursor)
                .nth(1)
                .is_some_and(|c| c.kind() == "(")
        }
        _ => false,
    }
}

/// The member a `suffix_expression` reads of what it begins with (`c.total`):
/// the value and the member's name.
fn member<'t>(node: Node<'t>, src: &str) -> Option<(Node<'t>, String)> {
    if node.kind() != "suffix_expression" {
        return None;
    }
    let mut cursor = node.walk();
    let children: Vec<Node> = node.children(&mut cursor).collect();
    let [value, dot, name] = children.as_slice() else {
        return None;
    };
    // (Of the last operand, as a call is: `a * c.total` reads as `(a *
    // c).total`.)
    (dot.kind() == "." && name.kind() == "identifier")
        .then(|| (callee_of(*value), text(*name, src).to_string()))
}

/// The name a bare callee is: `F` of `F` and of `F<int>`.
fn bare_name(callee: Node, src: &str) -> Option<String> {
    let callee = match callee.kind() {
        "generic_expression" => unwrap(callee.named_child(0)?),
        _ => callee,
    };
    if callee.kind() != "name_segment" {
        return None;
    }
    let mut cursor = callee.walk();
    callee
        .named_children(&mut cursor)
        .find(|c| c.kind() == "identifier")
        .map(|name| text(name, src).to_string())
}

/// What a value a method is called on is known to be.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    /// `this`.
    Own,
    /// Of a type said, exactly it or not.
    Typed(String, bool),
    /// At the end of a chain from a type or a function's result
    /// ([`THROUGH`], [`RETURNED`]): the root, then each field and method.
    Chain(String, Vec<String>),
    /// A path of names nothing of the callable binds: a module's, a
    /// class's.
    Path(String),
    Unknown,
}

/// What the graph needs of the callable a call is in.
struct Around<'a> {
    bound: &'a HashMap<String, Bound>,
    /// The class the callable is a member of.
    class: Option<&'a str>,
    /// The fields the file's classes declare, by class and name.
    fields: &'a HashMap<(String, String), String>,
}

/// What `value` is ([`Value`]), read from how it is written.
fn value_kind(value: Node, src: &str, around: &Around, depth: usize) -> Value {
    if depth > 12 {
        return Value::Unknown;
    }
    let value = unwrap(value);
    match value.kind() {
        "this_expression" => Value::Own,
        "name_segment" | "generic_expression" => {
            let Some(name) = bare_name(value, src) else {
                return Value::Unknown;
            };
            match around.bound.get(&name) {
                Some(Bound::Typed(ty, exact)) => Value::Typed(ty.clone(), *exact),
                Some(Bound::Result(function)) => {
                    Value::Chain(format!("{RETURNED}{function}"), Vec::new())
                }
                Some(Bound::Unknown) => Value::Unknown,
                // A field of its class, read bare.
                None => match around
                    .class
                    .and_then(|class| around.fields.get(&(class.to_string(), name.clone())))
                {
                    Some(ty) => Value::Typed(ty.clone(), false),
                    None => Value::Path(name),
                },
            }
        }
        "suffix_expression" | "call_expression" if is_call(value) => {
            let callee = match value.child_by_field_name("function").or(value.child(0)) {
                Some(callee) => unwrap(callee),
                None => return Value::Unknown,
            };
            if let Some(function) = bare_name(callee, src) {
                // (A value called is no function of the project's.)
                return match around.bound.contains_key(&function) {
                    true => Value::Unknown,
                    false => Value::Chain(format!("{RETURNED}{function}"), Vec::new()),
                };
            }
            let Some((on, method)) = member(callee, src) else {
                return Value::Unknown;
            };
            match value_kind(on, src, around, depth + 1) {
                Value::Own => match around.class {
                    Some(class) => Value::Chain(format!("{RETURNED}{class}#{method}"), Vec::new()),
                    None => Value::Unknown,
                },
                Value::Typed(ty, _) => Value::Chain(format!("{RETURNED}{ty}#{method}"), Vec::new()),
                Value::Chain(root, mut steps) => {
                    steps.push(format!("{method}()"));
                    Value::Chain(root, steps)
                }
                // (A module's function, or a class's: by its last name, as
                // a type's method is looked up.)
                Value::Path(path) => {
                    let last = path.rsplit('.').next().unwrap_or(&path);
                    Value::Chain(format!("{RETURNED}{last}#{method}"), Vec::new())
                }
                Value::Unknown => Value::Unknown,
            }
        }
        "suffix_expression" => {
            let Some((on, field)) = member(value, src) else {
                return Value::Unknown;
            };
            match value_kind(on, src, around, depth + 1) {
                Value::Own => match around.class {
                    Some(class) => match around.fields.get(&(class.to_string(), field.clone())) {
                        Some(ty) => Value::Typed(ty.clone(), false),
                        None => Value::Chain(class.to_string(), vec![field]),
                    },
                    None => Value::Unknown,
                },
                Value::Typed(ty, _) => match around.fields.get(&(ty.clone(), field.clone())) {
                    Some(of) => Value::Typed(of.clone(), false),
                    None => Value::Chain(ty, vec![field]),
                },
                Value::Chain(root, mut steps) => {
                    steps.push(field);
                    Value::Chain(root, steps)
                }
                Value::Path(path) => Value::Path(format!("{path}.{field}")),
                Value::Unknown => Value::Unknown,
            }
        }
        _ => Value::Unknown,
    }
}

/// The call sites of a Dafny file, each attributed to the innermost
/// callable of the outline around it.
pub fn calls(root: Node, src: &str, symbols: &[Located]) -> Vec<CallSite> {
    let callable: HashSet<&str> = symbols
        .iter()
        .filter(|l| crate::outline::is_callable(&l.symbol.kind))
        .map(|l| l.symbol.name.as_str())
        .collect();
    // The fields the file's own classes declare: a value read through one
    // is of its type with no other file read.
    let mut fields: HashMap<(String, String), String> = HashMap::new();
    let mut aliases: HashMap<String, String> = HashMap::new();
    // The names that are modules in the file: the ones it declares, and
    // the ones its imports bind (`import Seq`, `import S = Std.Seq`).
    let mut modules: HashSet<String> = HashSet::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "module_definition" => {
                if let Some(name) = node.child_by_field_name("name") {
                    modules.extend(
                        text(name, src)
                            .split('.')
                            .map(|part| part.trim().to_string()),
                    );
                }
            }
            "module_import" => {
                let mut cursor = node.walk();
                let named = node
                    .child_by_field_name("name")
                    .or_else(|| {
                        node.named_children(&mut cursor)
                            .find(|c| c.kind() == "qualified_name")
                    })
                    .map(|name| text(name, src));
                if let Some(last) = named.and_then(|name| name.rsplit('.').next()) {
                    modules.insert(last.trim().to_string());
                }
            }
            "field_decl" | "constant_field_decl" | "datatype_formal" => {
                if let (Some(class), Some(name), Some(ty)) = (
                    class_of(node, src),
                    node.child_by_field_name("name"),
                    declared_type(node, src),
                ) {
                    fields.insert((class, text(name, src).to_string()), ty);
                }
            }
            "synonym_type_decl" => {
                if let (Some(name), Some(ty)) =
                    (node.child_by_field_name("name"), declared_type(node, src))
                {
                    aliases.insert(text(name, src).to_string(), ty);
                }
            }
            "block_statement" | "function_body" => continue,
            _ => {}
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    // A type by another name is that type (`type Money = Amount`).
    let real = |ty: String| -> String {
        let mut ty = ty;
        for _ in 0..4 {
            match aliases.get(&ty) {
                Some(of) if *of != ty => ty = of.clone(),
                _ => break,
            }
        }
        ty
    };

    let mut out = Vec::new();
    // (The node, the callable around it by its name, and that callable's
    // declaration.)
    let mut stack: Vec<(Node, Option<(String, usize)>)> = vec![(root, None)];
    let mut bound: HashMap<usize, HashMap<String, Bound>> = HashMap::new();
    let mut decls: HashMap<usize, Node> = HashMap::new();
    let none = HashMap::new();
    while let Some((node, enclosing)) = stack.pop() {
        let kind = node.kind();
        let own = FN_KINDS.contains(&kind).then(|| {
            let name = match node.child_by_field_name("name") {
                Some(name) => text(name, src).to_string(),
                None => CONSTRUCTOR.to_string(),
            };
            callable.contains(name.as_str()).then(|| {
                decls.insert(node.id(), node);
                (name, node.id())
            })
        });
        let current = own.flatten().or(enclosing);
        let site = |callee: String,
                    method: bool,
                    receiver: Option<Receiver>,
                    qualifier: Option<String>,
                    arity: Option<u8>| CallSite {
            caller: current.as_ref().map(|(name, _)| name.clone()),
            callee,
            method,
            receiver,
            qualifier,
            arity,
            arguments: None,
            more_lists: 0,
            constant: None,
            line: node.start_position().row + 1,
        };
        // (What stands between its parentheses, each argument a node.)
        let arity = |call: Node| -> Option<u8> {
            let mut cursor = call.walk();
            let count = call
                .children(&mut cursor)
                .skip_while(|c| c.kind() != "(")
                .take_while(|c| c.kind() != ")")
                .filter(|c| c.is_named())
                .count();
            u8::try_from(count).ok()
        };
        let decl = current.as_ref().and_then(|(_, id)| decls.get(id).copied());
        let names = match decl {
            Some(decl) => bound
                .entry(decl.id())
                .or_insert_with(|| bound_in(decl, src, &modules)),
            None => &none,
        };
        let class = decl.and_then(|decl| class_of(decl, src));
        let around = Around {
            bound: names,
            class: class.as_deref(),
            fields: &fields,
        };
        if kind == "rhs"
            && let Some((class, named)) = built(node, src, &modules)
        {
            // `new Cart(…)`, `new Cart.Init(…)`: the class's constructor.
            // (`new Cart` alone runs none.)
            let mut cursor = node.walk();
            if named.is_some() || node.children(&mut cursor).any(|c| c.kind() == "(") {
                out.push(site(
                    named.unwrap_or_else(|| CONSTRUCTOR.to_string()),
                    true,
                    Some(Receiver::Type(real(class))),
                    None,
                    arity(node),
                ));
            }
        } else if is_call(node)
            && let Some(callee) = node
                .child_by_field_name("function")
                .or(node.child(0))
                .map(callee_of)
        {
            if let Some(name) = bare_name(callee, src) {
                // (A value called — a parameter, a local holding a
                // function — is what was passed.)
                if !names.contains_key(&name) {
                    out.push(site(name, false, None, None, arity(node)));
                }
            } else if let Some((on, name)) = member(callee, src) {
                let (receiver, qualifier) = match value_kind(on, src, &around, 0) {
                    Value::Own => (Some(Receiver::Own), None),
                    Value::Typed(ty, true) => (Some(Receiver::Type(real(ty))), None),
                    Value::Typed(ty, false) => (Some(Receiver::Declared(real(ty))), None),
                    Value::Chain(root, steps) if steps.is_empty() => {
                        (Some(Receiver::Declared(root)), None)
                    }
                    Value::Chain(root, steps) => (
                        Some(Receiver::Declared(format!(
                            "{THROUGH}{}|{}",
                            real(root),
                            steps.join("|")
                        ))),
                        None,
                    ),
                    Value::Path(path) => (None, Some(path)),
                    Value::Unknown => (None, None),
                };
                out.push(site(name, true, receiver, qualifier, arity(node)));
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::{Lang, parse};

    fn read(src: &str) -> (Vec<CallSite>, Context) {
        let tree = parse(src, Lang::Dafny).unwrap();
        let symbols = crate::outline::located_in(&tree, src, Lang::Dafny);
        (
            calls(tree.root_node(), src, &symbols),
            context(src, &symbols),
        )
    }

    /// A call's caller, callee and what it was made on, as one line.
    fn shown(call: &CallSite) -> String {
        let on = match (&call.receiver, &call.qualifier) {
            (Some(Receiver::Own), _) => "this.".to_string(),
            (Some(Receiver::Type(ty)), _) => format!("={ty}."),
            (Some(Receiver::Declared(ty)), _) => format!("{ty}."),
            (None, Some(path)) => format!("@{path}."),
            (None, None) if call.method => "?.".to_string(),
            (None, None) => String::new(),
        };
        format!(
            "{} > {on}{}",
            call.caller.as_deref().unwrap_or("-"),
            call.callee
        )
    }

    #[test]
    fn calls_say_what_they_are_made_on() {
        let src = "module M {\n  import U = Util.Math\n  class C {\n    var other: C\n    constructor Init(n: nat) { }\n    constructor() { }\n    method Go(c: C, xs: seq<int>) returns (r: nat)\n      requires Valid(xs)\n    {\n      var d := new C.Init(1);\n      var e := new C();\n      r := U.Double(1);\n      c.Go(d, xs);\n      this.Go(d, xs);\n      other.Go(d, xs);\n      d.Go(d, xs);\n      Helper<int>(1);\n      var k := C.Make();\n      var f := (y: int) => Twice(y);\n      r := f(2);\n      var m := Find(1);\n      m.Go(d, xs);\n      c.other.Go(d, xs);\n      Find(2).other.Go(d, xs);\n      xs[0].Go(d, xs);\n      r := r + Twice(1) * c.Go(d, xs) + 2;\n      assert !Valid(xs) || r < Helper(1);\n    }\n  }\n}\n";
        let (calls, _) = read(src);
        let shown: Vec<String> = calls.iter().map(shown).collect();
        assert_eq!(
            shown,
            [
                "Go > Valid",
                "Go > =C.Init",
                "Go > =C.constructor",
                "Go > @U.Double",
                "Go > C.Go",
                "Go > this.Go",
                "Go > C.Go",
                "Go > =C.Go",
                "Go > Helper",
                "Go > @C.Make",
                "Go > Twice",
                "Go > Find",
                "Go > \u{2192}Find.Go",
                "Go > C.Go",
                "Go > \u{21a6}\u{2192}Find|other.Go",
                "Go > Find",
                "Go > ?.Go",
                "Go > C.Go",
                "Go > Twice",
                "Go > Helper",
                "Go > Valid",
            ]
        );
        assert_eq!(calls[1].arity, Some(1));
        assert_eq!(calls[4].arity, Some(2));
    }

    #[test]
    fn a_file_says_its_modules_classes_and_fields() {
        let src = "abstract module Base { function Id(x: int): int }\nmodule Impl refines Base {\n  import opened W = Wrappers\n  import Std.Seq\n  datatype Shape = Circle(r: real, of: Shape) {\n    function Area(): real { 1.0 }\n    static function Unit(): Shape { Unit() }\n  }\n  type Round = s: Shape | true witness *\n  const Origin: Shape := Shape.Unit()\n  module Inner { method Run() returns (s: Shape) { } }\n}\nmethod Main() { }\n";
        let (_, context) = read(src);
        assert_eq!(
            context.places,
            [
                (1, "Base".to_string()),
                (6, "Impl#Shape".to_string()),
                (7, "Impl#Shape".to_string()),
                (11, "Impl.Inner".to_string()),
                (13, String::new()),
            ]
        );
        assert_eq!(context.opened, ["Impl>>Base", "Impl>Wrappers"]);
        assert_eq!(
            context.names,
            [
                ("Impl>W".to_string(), "Wrappers".to_string()),
                ("Impl>Seq".to_string(), "Std.Seq".to_string()),
            ]
        );
        assert_eq!(
            context.fields,
            [
                ("Shape".to_string(), "of".to_string(), "Shape".to_string()),
                (
                    "Impl".to_string(),
                    "Origin".to_string(),
                    "Shape".to_string()
                ),
            ]
        );
        assert_eq!(
            context.returns,
            [(7, "Shape".to_string()), (11, "Shape".to_string())]
        );
        assert_eq!(
            context.aliases,
            [("Round".to_string(), "Shape".to_string())]
        );
    }

    /// A module's names are looked up through what it refines and what it
    /// opens; a refined module from where the refining one stands.
    #[test]
    fn a_modules_names_come_through_refinement_and_opened_modules() {
        let places = ["Abs", "Conc", "Nat", "Wide", "Reader", "A.B.Deep", "A.Base"];
        let opened = [
            "Mid>>Abs",
            "Conc>>Mid",
            "User>Conc",
            "Reader>Wide",
            "A.B.Deep>>Base",
        ];
        let names = [
            ("User>C", "Conc"),
            ("Wide>Small", "Nat"),
            ("Reader>Wide", "Wide"),
            ("Top>Deep", "A.B.Deep"),
        ];
        let modules = Modules::of(
            places.iter().copied(),
            opened.iter().copied(),
            names.iter().copied(),
        );
        assert_eq!(modules.refined("Conc"), ["Mid", "Abs"]);
        // (`refines Base` in `module A.B.Deep` is `A.Base`.)
        assert_eq!(modules.refined("A.B.Deep"), ["A.Base"]);
        assert_eq!(modules.opens("User"), ["Conc", "Mid", "Abs"]);
        assert_eq!(modules.path("C", "User").as_deref(), Some("Conc"));
        assert_eq!(modules.path("Deep", "Top").as_deref(), Some("A.B.Deep"));
        // `Small` is `Wide`'s name, read in `Reader` which opens it — and
        // through `Wide` by its path.
        assert_eq!(modules.path("Small", "Reader").as_deref(), Some("Nat"));
        assert_eq!(modules.path("Wide.Small", "Reader").as_deref(), Some("Nat"));
        assert_eq!(modules.path("Small", "User"), None);
    }

    /// Where the grammar gives up on part of a file, what follows is
    /// still its module's: read from the text.
    #[test]
    fn a_module_is_read_from_the_text_where_the_tree_has_none() {
        let src = "\
module {:options \"-functionSyntax:4\"} Outer.Shop {
  function First(): int { 1 }
  abstract module Inner {
    class Cart {
      function Total(): int { 2 }
    }
  }
}
function Top(): int { 3 }
";
        assert_eq!(modules_by_text(src, 1), "Outer.Shop");
        assert_eq!(modules_by_text(src, 4), "Outer.Shop.Inner");
        assert_eq!(modules_by_text(src, 8), "");
        assert_eq!(module_header("module A.B {").as_deref(), Some("A.B"));
        assert_eq!(module_header("modules := 3;"), None);
    }
}
