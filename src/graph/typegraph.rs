//! The project's types and how they relate: a node per struct, class, enum,
//! interface, trait, union or type alias the API index lists, and an edge
//! where one names another — in its declaration ([`Relation::Inherits`]:
//! `extends`, `implements`, `with`, a Python base, a Rust supertrait or
//! trait impl, a C++ base) or in its own members and their signatures
//! ([`Relation::Uses`]: a field's type, a variant's payload, a method's
//! parameter or return type).
//!
//! Built from the Docs index (`DocItem::refs`, the words a type's text
//! names; see `clew_core::apidoc`) and, for Rust, the structure index (whose
//! `impl Trait for Type` blocks the docs do not list), resolved against the
//! project's own type names: a word that is no project type is dropped, so
//! `Vec`, `String` and a field's name cost nothing. A name resolves only
//! within its language, and only to a kind it can mean: an inherited name
//! to a kind one can inherit from (in Rust, a trait — `impl Read for X`
//! names `std::io::Read`, never a project enum or struct called `Read`).
//! When several project types share a name, the one in the same file wins,
//! then the one in the same folder; past that the name is ambiguous and
//! draws no edge — a wrong edge misleads, a missing one only omits. Types
//! declared inside a function are local to it and are not nodes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use clew_core::apidoc::{BASE_REF, FACT_REF};
use clew_protocol::{DocFile, DocItem, StructureIndex};

pub use clew_core::outline::TYPE_KINDS;

/// Whether an item of `kind` is a function or method (whose body's types are
/// its own).
pub(crate) fn is_callable_kind(kind: &str) -> bool {
    matches!(
        kind,
        "function" | "method" | "constructor" | "fn" | "func" | "procedure"
    )
}

/// The languages whose types can name one another's: a TypeScript file and a
/// JavaScript one, a C header and the C++ that includes it.
fn family(lang: Option<&str>) -> Option<&str> {
    match lang? {
        "typescript" | "tsx" | "javascript" | "jsx" => Some("js"),
        "c" | "cpp" => Some("c"),
        // A Kotlin class extends a Java one, a Scala trait a Java interface:
        // one class path.
        "java" | "kotlin" | "scala" => Some("jvm"),
        other => Some(other),
    }
}

/// Whether `signature` is a C typedef that gives a struct, union or enum
/// its own name again and nothing else: `typedef struct Order Order`.
fn names_its_own_tag(signature: &str, name: &str) -> bool {
    let words: Vec<&str> = signature.trim_end_matches(';').split_whitespace().collect();
    matches!(
        words[..],
        ["typedef", "struct" | "union" | "enum" | "class", tag, alias] if tag == name && alias == name
    )
}

/// The last part of a name written through its module or namespace:
/// `Line` of Elixir's `Shop.Line`, `Priced` of Ruby's `Shop::Priced`.
fn last_part(name: &str) -> &str {
    name.rsplit(['.', ':']).next().unwrap_or(name)
}

/// Whether a name as written and a type's name can be one type: the shorter
/// is the longer's end, part for part — `Line` and `Shop.Line`, not
/// `Billing.Line` and `Shop.Line`.
fn names_agree(written: &str, name: &str) -> bool {
    let parts = |name: &str| -> Vec<String> {
        name.split(['.', ':'])
            .filter(|part| !part.is_empty())
            .map(str::to_string)
            .collect()
    };
    let (a, b) = (parts(written), parts(name));
    a.iter().rev().zip(b.iter().rev()).all(|(a, b)| a == b)
}

/// Whether `signature` is an Erlang type that names the record of its own
/// name and nothing else: `-type order() :: #order{}.`
fn names_its_own_record(signature: &str, name: &str) -> bool {
    signature
        .split_once("::")
        .map(|(_, record)| record.trim().trim_end_matches('.').trim_end())
        .and_then(|record| record.strip_prefix('#')?.strip_suffix("{}"))
        .is_some_and(|record| record.trim() == name)
}

/// Whether a type of `kind` can be inherited from by a type of `lang`: in
/// Rust only a trait is implemented or extended; elsewhere anything but an
/// enum or a union can be a base.
fn inheritable(kind: &str, lang: Option<&str>) -> bool {
    match lang {
        // (As in Blood, whose services are what a layer gives.)
        Some("rust" | "rattle") => kind == "trait",
        Some("blood") => matches!(kind, "trait" | "interface"),
        // `extends` takes a structure or a class.
        Some("lean") => matches!(kind, "struct" | "class"),
        _ => !matches!(kind, "enum" | "union"),
    }
}

/// How one type relates to another, strongest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Relation {
    /// The first extends, implements or is a subtype of the second.
    Inherits,
    /// The first names the second in a field, a variant, or a member's
    /// signature.
    Uses,
}

/// One of a type's own members — a field, a variant, a method — as the
/// index lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    pub kind: String,
    /// 1-based line it is declared at, in its type's file.
    pub line: usize,
    pub signature: String,
}

impl Member {
    /// Its name as a row says it: a method's with the brackets that tell
    /// it from a field (`total()`).
    pub fn said(&self) -> String {
        if is_callable_kind(&self.kind) {
            format!("{}()", self.name)
        } else {
            self.name.clone()
        }
    }
}

/// One type of the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeNode {
    pub name: String,
    pub kind: String,
    /// Absolute path of the defining file.
    pub file: PathBuf,
    /// Project-relative path of the defining file.
    pub rel: String,
    /// 1-based definition line.
    pub line: usize,
    pub public: bool,
    /// Which type of its name in its file this is (0-based, by line): with
    /// its file and name, what Explain All keeps it under — as a function
    /// is kept by its ordinal, which an edit elsewhere in the file leaves
    /// alone.
    pub ordinal: u32,
    /// Its declaration, as the index lists it.
    pub signature: String,
    /// Its doc comment, as the index lists it: empty where it has none.
    pub doc: String,
    /// Its own members, in source order.
    pub members: Vec<Member>,
}

/// The most a type's doc comment says of it in a line, in characters.
const ABOUT_MAX: usize = 200;

impl TypeNode {
    /// What its doc comment says it is: the first sentence of the
    /// comment's first paragraph, plain, as one line. None where it has no
    /// comment, or one that opens with something other than prose (a
    /// heading, a code block, a table).
    pub fn about(&self) -> Option<String> {
        let first = self
            .doc
            .split("\n\n")
            .map(str::trim)
            .find(|part| !part.is_empty())?;
        if ["#", "```", "|", "<", "- ", "* ", "!["]
            .iter()
            .any(|mark| first.starts_with(mark))
        {
            return None;
        }
        // Its code marks and links go: the line is plain text.
        let plain = first.replace('`', "");
        crate::architecture::first_sentence(&plain, ABOUT_MAX)
    }
}

/// The types and their relations (see the module docs).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TypeGraph {
    pub nodes: Vec<TypeNode>,
    /// `(from, to, relation)`, each pair once, `Inherits` winning over `Uses`.
    pub edges: Vec<(usize, usize, Relation)>,
    /// Per edge, the members of its first type that name its second, as
    /// indices into that type's [`TypeNode::members`]: what the edge goes
    /// through. None for an edge its declaration alone draws (a base, a
    /// generic bound), or lines of its body the index lists no member for.
    through: Vec<Vec<u32>>,
    /// Per type, its edges out and its edges in, as indices into `edges`.
    out: Vec<Vec<usize>>,
    into: Vec<Vec<usize>>,
    fan_in: Vec<usize>,
    fan_out: Vec<usize>,
    subtypes: Vec<usize>,
    /// Per type, whether it is the project's own ([`is_own`]).
    own: Vec<bool>,
}

/// Whether the code in the file at `rel` is the project's own: not a
/// test's or a fixture's, and not a dependency kept in its tree — as the
/// Weak Spots page tells them (`weakspots::is_test_path`,
/// `weakspots::is_vendored_path`).
fn is_own(rel: &str) -> bool {
    use clew_core::weakspots::{is_test_path, is_vendored_path};
    !is_test_path(rel) && !is_vendored_path(rel)
}

/// One end of a type's relation to another ([`TypeGraph::leads_to`],
/// [`TypeGraph::led_from`]): the other type, how the two relate, and the
/// members of the type the edge starts at that name the one it ends at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Related<'a> {
    pub other: usize,
    pub relation: Relation,
    pub through: &'a [u32],
}

impl TypeGraph {
    /// From the API index of every file (`files`, as the server or the local
    /// build lists them) and the Rust structure index. Deterministic: nodes
    /// by path then line, edges by their nodes.
    pub fn build(root: &Path, files: &[DocFile], structure: &StructureIndex) -> TypeGraph {
        struct Raw {
            node: TypeNode,
            refs: Vec<String>,
            /// The bases its body gives it (`apidoc::BASE_REF`).
            bases: Vec<String>,
            signature: String,
            lang: Option<&'static str>,
            /// A Ruby module: a type where a class mixes it in, and a
            /// namespace otherwise.
            mixin: bool,
        }
        /// An Elixir `defimpl`, or a Swift extension's conformance: the
        /// protocol, what it is implemented for, the file it is written in
        /// and its language.
        struct Impl {
            protocol: String,
            of: Vec<String>,
            rel: String,
            lang: &'static str,
        }
        let mut raws: Vec<Raw> = Vec::new();
        let mut impls: Vec<Impl> = Vec::new();
        /// Where [`collect`] is, and what it fills.
        struct Into<'a> {
            rel: &'a str,
            file: &'a Path,
            lang: Option<&'static str>,
            raws: &'a mut Vec<Raw>,
            impls: &'a mut Vec<Impl>,
        }
        fn collect(items: &[DocItem], parent: Option<(&DocItem, bool)>, into: &mut Into<'_>) {
            let (rel, file, lang) = (into.rel, into.file, into.lang);
            for item in items {
                // A type declared in a function body is that function's.
                let local = parent.is_some_and(|(p, _)| is_callable_kind(&p.kind));
                let mut refs: Vec<String> = Vec::new();
                let mut bases: Vec<String> = Vec::new();
                let mut facts: Vec<&str> = Vec::new();
                for written in &item.refs {
                    if let Some(base) = written.strip_prefix(BASE_REF) {
                        bases.push(base.to_string());
                    } else if let Some(fact) = written.strip_prefix(FACT_REF) {
                        facts.push(fact);
                    } else {
                        refs.push(written.clone());
                    }
                }
                // An Elixir module's own type, `t`: the module's, below.
                let own_type = |child: &&DocItem| child.kind == "type" && child.name == "t";
                let kind: Option<&str> = match (lang, item.kind.as_str()) {
                    // An Elixir module is a type by what it holds: a struct
                    // (`defstruct`, an Ecto schema), a protocol or a
                    // behaviour (its `@callback`s), the home of a type `t`
                    // — which is then the module, as `Order.t()` reads — or
                    // a `@behaviour` it takes on, as a class implements an
                    // interface (Plug's `Plug.Logger` is a `Plug`).
                    (Some("elixir"), "module") => {
                        if facts.contains(&"struct") {
                            Some("struct")
                        } else if item.signature.starts_with("defprotocol")
                            || facts.contains(&"behaviour")
                        {
                            Some("interface")
                        } else if item.children.iter().any(|c| own_type(&c)) {
                            Some("type")
                        } else if !bases.is_empty() {
                            Some("module")
                        } else {
                            None
                        }
                    }
                    (Some("elixir"), "type")
                        if parent.is_some_and(|(_, typed)| typed) && own_type(&item) =>
                    {
                        None
                    }
                    (Some("elixir"), "impl") => {
                        let mut named = refs.iter().cloned();
                        if let Some(protocol) = named.next() {
                            let mut of: Vec<String> = named.collect();
                            // Written in the module it is for, it names none.
                            if let (true, Some((module, _))) = (of.is_empty(), parent) {
                                of.push(module.name.clone());
                            }
                            into.impls.push(Impl {
                                protocol,
                                of,
                                rel: rel.to_string(),
                                lang: "elixir",
                            });
                        }
                        None
                    }
                    // A Swift `extension Item: Priced` makes the type it
                    // extends conform: the type implements the protocol,
                    // wherever the extension is written.
                    (Some("swift"), "impl") => {
                        for protocol in inherited_names(&item.signature, lang) {
                            into.impls.push(Impl {
                                protocol,
                                of: vec![item.name.clone()],
                                rel: rel.to_string(),
                                lang: "swift",
                            });
                        }
                        None
                    }
                    // A Blood `impl Priced for Line` gives the type the
                    // trait, wherever it is written.
                    (Some("blood"), "impl") => {
                        if let Some((protocol, of)) = clew_core::blood::implemented(&item.name) {
                            into.impls.push(Impl {
                                protocol: protocol.to_string(),
                                of: vec![of.to_string()],
                                rel: rel.to_string(),
                                lang: "blood",
                            });
                        }
                        None
                    }
                    (Some("ruby"), "module") => Some("mixin"),
                    (_, kind) if TYPE_KINDS.contains(&kind) => Some(kind),
                    _ => None,
                };
                let kind = kind.filter(|_| !local);
                if lang == Some("elixir")
                    && kind.is_some()
                    && let Some(own) = item.children.iter().find(own_type)
                {
                    refs.extend(own.refs.iter().cloned());
                }
                if let Some(kind) = kind {
                    into.raws.push(Raw {
                        node: TypeNode {
                            name: item.name.clone(),
                            kind: kind.to_string(),
                            file: file.to_path_buf(),
                            rel: rel.to_string(),
                            line: item.line,
                            public: item.public,
                            ordinal: 0,
                            signature: item.signature.clone(),
                            doc: item.doc.clone(),
                            members: item
                                .children
                                .iter()
                                // A type declared inside it is a type of
                                // its own, not what it holds.
                                .filter(|child| !TYPE_KINDS.contains(&child.kind.as_str()))
                                .map(|child| Member {
                                    name: child.name.clone(),
                                    kind: child.kind.clone(),
                                    line: child.line,
                                    signature: child.signature.clone(),
                                })
                                .collect(),
                        },
                        refs,
                        bases,
                        signature: item.signature.clone(),
                        lang,
                        mixin: lang == Some("ruby") && item.kind == "module",
                    });
                }
                collect(&item.children, Some((item, kind.is_some())), into);
            }
        }
        for f in files {
            let file = root.join(&f.rel);
            let lang = crate::highlight::detect(&file);
            let mut into = Into {
                rel: &f.rel,
                file: &file,
                lang,
                raws: &mut raws,
                impls: &mut impls,
            };
            collect(&f.items, None, &mut into);
        }
        // A Ruby module is a type where a class or module mixes it in
        // (`include Priced`); one nothing mixes in is a namespace.
        let mixed: HashSet<String> = raws
            .iter()
            .filter(|r| r.lang == Some("ruby"))
            .flat_map(|r| r.bases.iter().map(|base| last_part(base).to_string()))
            .collect();
        raws.retain(|r| !r.mixin || mixed.contains(last_part(&r.node.name)));
        // C: `typedef struct Order Order;` names again a struct declared
        // apart (`struct Order { … };`, in this header or another file).
        // One type to the language, and two to a map that draws no arrow
        // to a name two types answer to: the typedef is left out where the
        // project has the type it names. So is Erlang's `-type order() ::
        // #order{}.`, the record `order` under a type's name.
        let renames = |r: &Raw| match family(r.lang) {
            Some("c") => names_its_own_tag(&r.signature, &r.node.name),
            Some("erlang") => names_its_own_record(&r.signature, &r.node.name),
            _ => false,
        };
        let defined: HashSet<(Option<&str>, String)> = raws
            .iter()
            .filter(|r| !renames(r))
            .map(|r| (family(r.lang), r.node.name.clone()))
            .collect();
        raws.retain(|r| !(renames(r) && defined.contains(&(family(r.lang), r.node.name.clone()))));
        raws.sort_by(|a, b| {
            a.node
                .rel
                .cmp(&b.node.rel)
                .then_with(|| a.node.line.cmp(&b.node.line))
                .then_with(|| a.node.name.cmp(&b.node.name))
        });
        // Each by which of its name in its file it is, in line order.
        let mut named: HashMap<(String, String), u32> = HashMap::new();
        for r in &mut raws {
            let nth = named
                .entry((r.node.rel.clone(), r.node.name.clone()))
                .or_default();
            r.node.ordinal = *nth;
            *nth += 1;
        }
        // By the last part of its name: an Elixir module is `Shop.Line` to
        // the outline and `Line` to a file that aliases it.
        let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, r) in raws.iter().enumerate() {
            by_name.entry(last_part(&r.node.name)).or_default().push(i);
        }
        // `name`, written in a `lang` file at `rel`, as a type other than
        // `skip` — or `None` (see the module docs).
        let lookup = |name: &str,
                      lang: Option<&'static str>,
                      rel: &str,
                      skip: Option<usize>,
                      inherited: bool|
         -> Option<usize> {
            let fits: Vec<usize> = by_name
                .get(last_part(name))?
                .iter()
                .copied()
                .filter(|&j| Some(j) != skip)
                .filter(|&j| family(raws[j].lang) == family(lang))
                .filter(|&j| !inherited || inheritable(&raws[j].node.kind, lang))
                .filter(|&j| names_agree(name, &raws[j].node.name))
                .collect();
            let only = |picked: Vec<usize>| (picked.len() == 1).then(|| picked[0]);
            if fits.len() <= 1 {
                return fits.first().copied();
            }
            let dir = |rel: &str| rel.rsplit_once('/').map_or("", |(d, _)| d).to_string();
            // The one of that very name, among several of its last part.
            only(
                fits.iter()
                    .copied()
                    .filter(|&j| raws[j].node.name == name)
                    .collect(),
            )
            .or_else(|| {
                only(
                    fits.iter()
                        .copied()
                        .filter(|&j| raws[j].node.rel == rel)
                        .collect(),
                )
            })
            .or_else(|| {
                only(
                    fits.iter()
                        .copied()
                        .filter(|&j| dir(&raws[j].node.rel) == dir(rel))
                        .collect(),
                )
            })
        };
        // `name` as type `from` means it.
        let resolve = |name: &str, from: usize, inherited: bool| -> Option<usize> {
            let here = &raws[from];
            lookup(name, here.lang, &here.node.rel, Some(from), inherited)
        };
        // The structure index knows a Rust type's trait impls by the type's
        // bare name. With two Rust types of one name it cannot say whose an
        // impl is, and giving each all of them drew edges for impls it never
        // had: such a type draws none from it.
        let mut rust_named: HashMap<&str, usize> = HashMap::new();
        let rust = |lang: Option<&str>| matches!(lang, Some("rust" | "rattle"));
        for r in raws.iter().filter(|r| rust(r.lang)) {
            *rust_named.entry(r.node.name.as_str()).or_default() += 1;
        }
        let mut inherits: HashSet<(usize, usize)> = HashSet::new();
        let mut uses: HashSet<(usize, usize)> = HashSet::new();
        // An Elixir type implements each protocol a `defimpl` gives it, a
        // Swift type each its extensions conform it to, wherever that is
        // written.
        for implemented in &impls {
            let at = |name: &str, inherited: bool| {
                lookup(
                    name,
                    Some(implemented.lang),
                    &implemented.rel,
                    None,
                    inherited,
                )
            };
            let Some(protocol) = at(&implemented.protocol, true) else {
                continue;
            };
            for of in &implemented.of {
                if let Some(of) = at(of, false).filter(|&of| of != protocol) {
                    inherits.insert((of, protocol));
                }
            }
        }
        for (i, r) in raws.iter().enumerate() {
            let named = inherited_names(&r.signature, r.lang);
            for base in named.iter().chain(&r.bases) {
                if let Some(j) = resolve(base, i, true) {
                    inherits.insert((i, j));
                }
            }
            if rust(r.lang)
                && rust_named.get(r.node.name.as_str()) == Some(&1)
                && let Some(ts) = structure.by_type.get(&r.node.name)
            {
                for t in &ts.traits {
                    if let Some(j) = resolve(t, i, true) {
                        inherits.insert((i, j));
                    }
                }
            }
            for name in &r.refs {
                if let Some(j) = resolve(name, i, false)
                    && !inherits.contains(&(i, j))
                {
                    uses.insert((i, j));
                }
            }
        }
        let mut edges: Vec<(usize, usize, Relation)> = inherits
            .into_iter()
            .map(|(a, b)| (a, b, Relation::Inherits))
            .chain(uses.into_iter().map(|(a, b)| (a, b, Relation::Uses)))
            .collect();
        edges.sort();
        let n = raws.len();
        let mut fan_in = vec![0; n];
        let mut fan_out = vec![0; n];
        let mut subtypes = vec![0; n];
        let mut out = vec![Vec::new(); n];
        let mut into = vec![Vec::new(); n];
        for (at, &(a, b, rel)) in edges.iter().enumerate() {
            fan_out[a] += 1;
            fan_in[b] += 1;
            if rel == Relation::Inherits {
                subtypes[b] += 1;
            }
            out[a].push(at);
            into[b].push(at);
        }
        // The members an edge goes through: each of the type's whose
        // signature names the other, read as the type's own text was
        // (`apidoc::identifiers`) and resolved as its edges were.
        let mut through: Vec<Vec<u32>> = vec![Vec::new(); edges.len()];
        for (i, r) in raws.iter().enumerate() {
            if out[i].is_empty() {
                continue;
            }
            let edge_to: HashMap<usize, usize> =
                out[i].iter().map(|&at| (edges[at].1, at)).collect();
            let lang = r.lang.and_then(clew_core::highlight::Lang::from_key);
            for (m, member) in r.node.members.iter().enumerate() {
                for word in clew_core::apidoc::type_words(&member.signature, lang) {
                    if let Some(at) = resolve(word, i, false).and_then(|j| edge_to.get(&j))
                        && !through[*at].contains(&(m as u32))
                    {
                        through[*at].push(m as u32);
                    }
                }
            }
        }
        let own = raws.iter().map(|r| is_own(&r.node.rel)).collect();
        TypeGraph {
            nodes: raws.into_iter().map(|r| r.node).collect(),
            edges,
            through,
            out,
            into,
            fan_in,
            fan_out,
            subtypes,
            own,
        }
    }

    /// What type `id` leads to — its bases and what it uses — in the
    /// order of its edges.
    pub fn leads_to(&self, id: usize) -> impl Iterator<Item = Related<'_>> {
        self.ends(self.out.get(id), |&(_, to, _)| to)
    }

    /// What leads to type `id` — its subtypes and what uses it. Each
    /// through the members of the other type, the one its edge starts at.
    pub fn led_from(&self, id: usize) -> impl Iterator<Item = Related<'_>> {
        self.ends(self.into.get(id), |&(from, _, _)| from)
    }

    fn ends<'a>(
        &'a self,
        edges: Option<&'a Vec<usize>>,
        end: impl Fn(&(usize, usize, Relation)) -> usize + 'a,
    ) -> impl Iterator<Item = Related<'a>> {
        edges.into_iter().flatten().map(move |&at| Related {
            other: end(&self.edges[at]),
            relation: self.edges[at].2,
            through: &self.through[at],
        })
    }

    /// The type declared at `line` of `file`: where two are (two on one
    /// line), the one `label` names — a map's label for it is its name,
    /// or its name and what tells it from another of that name.
    pub fn at(&self, file: &Path, line: usize, label: &str) -> Option<usize> {
        (0..self.nodes.len())
            .filter(|&id| self.nodes[id].line == line && self.nodes[id].file == file)
            .max_by_key(|&id| label.contains(self.nodes[id].name.as_str()))
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    /// How many edges are inheritance.
    pub fn inherits_count(&self) -> usize {
        self.edges
            .iter()
            .filter(|e| e.2 == Relation::Inherits)
            .count()
    }

    /// How many types name this one.
    pub fn fan_in(&self, id: usize) -> usize {
        self.fan_in.get(id).copied().unwrap_or(0)
    }

    /// How many types this one names.
    pub fn fan_out(&self, id: usize) -> usize {
        self.fan_out.get(id).copied().unwrap_or(0)
    }

    /// How many types inherit from this one.
    pub fn subtypes(&self, id: usize) -> usize {
        self.subtypes.get(id).copied().unwrap_or(0)
    }

    /// How many types use this one: those that name it, less its subtypes
    /// — what its panel lists under "Used By".
    pub fn used_by(&self, id: usize) -> usize {
        self.fan_in(id) - self.subtypes(id)
    }

    /// How many types this one uses: those it names, less its bases —
    /// what its panel lists under "Uses".
    pub fn uses(&self, id: usize) -> usize {
        self.leads_to(id)
            .filter(|related| related.relation == Relation::Uses)
            .count()
    }

    /// The types most others use, most first, then by name; only those
    /// used at all. Not those most inherit from, which
    /// [`most_derived`](TypeGraph::most_derived) ranks: counted here too,
    /// a row said "used by 3" of a trait its panel listed two users of.
    pub fn most_referenced(&self, limit: usize) -> Vec<usize> {
        self.most_referenced_among(limit, |_| true)
    }

    /// The types most others inherit from.
    pub fn most_derived(&self, limit: usize) -> Vec<usize> {
        self.most_derived_among(limit, |_| true)
    }

    /// The types using the most others.
    pub fn most_dependent(&self, limit: usize) -> Vec<usize> {
        self.most_dependent_among(limit, |_| true)
    }

    /// [`most_referenced`](TypeGraph::most_referenced) among the types
    /// `among` takes: one language's, where the graph is narrowed to one.
    pub fn most_referenced_among(
        &self,
        limit: usize,
        among: impl Fn(&TypeNode) -> bool,
    ) -> Vec<usize> {
        self.ranked(limit, |id| self.used_by(id), among)
    }

    /// [`most_derived`](TypeGraph::most_derived) among the types `among`
    /// takes.
    pub fn most_derived_among(
        &self,
        limit: usize,
        among: impl Fn(&TypeNode) -> bool,
    ) -> Vec<usize> {
        self.ranked(limit, |id| self.subtypes(id), among)
    }

    /// [`most_dependent`](TypeGraph::most_dependent) among the types
    /// `among` takes.
    pub fn most_dependent_among(
        &self,
        limit: usize,
        among: impl Fn(&TypeNode) -> bool,
    ) -> Vec<usize> {
        let uses: Vec<usize> = (0..self.nodes.len()).map(|id| self.uses(id)).collect();
        self.ranked(limit, |id| uses[id], among)
    }

    /// The `limit` types `count` counts the most of, most first, then by
    /// name; none it counts nothing of. Of the project's own types, where
    /// it has any ([`is_own`]): a library kept in its tree and its tests'
    /// fixtures are no types of its design, and led its rankings — a
    /// vendored `Id` the third most used, every base type a fixture's.
    /// They stay on the map and in what the search finds. Of the types
    /// `among` takes.
    fn ranked(
        &self,
        limit: usize,
        count: impl Fn(usize) -> usize,
        among: impl Fn(&TypeNode) -> bool,
    ) -> Vec<usize> {
        let any_own = self.own.iter().any(|&own| own);
        let mut ids: Vec<usize> = (0..self.nodes.len())
            .filter(|&id| count(id) > 0 && (!any_own || self.own[id]))
            .filter(|&id| among(&self.nodes[id]))
            .collect();
        ids.sort_by(|&a, &b| {
            count(b)
                .cmp(&count(a))
                .then_with(|| self.nodes[a].name.cmp(&self.nodes[b].name))
                .then_with(|| self.nodes[a].rel.cmp(&self.nodes[b].rel))
        });
        ids.truncate(limit);
        ids
    }

    /// The edges without their relation, each pair once, for a layout.
    pub fn layout_edges(&self) -> Vec<(usize, usize)> {
        let mut pairs: Vec<(usize, usize)> = self.edges.iter().map(|&(a, b, _)| (a, b)).collect();
        pairs.dedup();
        pairs
    }
}

pub use clew_core::heritage::inherited_names;

#[cfg(test)]
mod tests {
    use super::*;

    /// A schema's tables are the type map's nodes and its foreign keys the
    /// edges between them (a view, to what it selects from); a Lean
    /// structure that `extends` another inherits from it. Built from the
    /// docs index the files themselves give.
    #[test]
    fn sql_tables_link_by_foreign_key_and_lean_structures_by_extends() {
        let sql = "CREATE TABLE users (id int PRIMARY KEY);\n\
                   CREATE TABLE orders (id int, user_id int);\n\
                   ALTER TABLE orders ADD CONSTRAINT fk FOREIGN KEY (user_id) REFERENCES users(id);\n\
                   CREATE VIEW recent AS SELECT * FROM orders;\n";
        let lean = "structure Point where\n  x : Nat\n\
                    structure Point3 extends Point where\n  z : Nat\n";
        let file = |rel: &str, source: &str, lang: &str| DocFile {
            rel: rel.into(),
            doc: String::new(),
            items: clew_core::apidoc::build_file(source, lang),
            terms: Vec::new(),
        };
        let graph = TypeGraph::build(
            Path::new("/p"),
            &[
                file("db/schema.sql", sql, "sql"),
                file("Geo/Point.lean", lean, "lean"),
            ],
            &StructureIndex::default(),
        );
        let id = |name: &str| graph.nodes.iter().position(|n| n.name == name).expect(name);
        assert_eq!(graph.nodes[id("orders")].kind, "table");
        assert_eq!(graph.nodes[id("recent")].kind, "view");
        let mut edges: Vec<(&str, &str, Relation)> = graph
            .edges
            .iter()
            .map(|&(a, b, r)| {
                (
                    graph.nodes[a].name.as_str(),
                    graph.nodes[b].name.as_str(),
                    r,
                )
            })
            .collect();
        edges.sort();
        assert_eq!(
            edges,
            [
                ("Point3", "Point", Relation::Inherits),
                ("orders", "users", Relation::Uses),
                ("recent", "orders", Relation::Uses),
            ]
        );
    }

    /// Solidity's contracts inherit from the contracts and interfaces they
    /// are declared `is`, past a base's constructor arguments; a struct, a
    /// state variable or a function that names a project type uses it.
    #[test]
    fn solidity_contracts_inherit_what_they_are_declared_is() {
        let fixture = include_str!("../../crates/clew-core/tests/fixtures/langs/a.sol");
        let more = "contract Token is Vault, IVault {\n    Ledger.Entry[] kept;\n}\n\
                    contract Bank is Owned(msg.sender) {\n    Vault vault;\n}\n";
        let file = |rel: &str, source: &str| DocFile {
            rel: rel.into(),
            doc: String::new(),
            items: clew_core::apidoc::build_file(source, "solidity"),
            terms: Vec::new(),
        };
        let graph = TypeGraph::build(
            Path::new("/p"),
            &[file("src/a.sol", fixture), file("src/b.sol", more)],
            &StructureIndex::default(),
        );
        let id = |name: &str| graph.nodes.iter().position(|n| n.name == name).expect(name);
        assert_eq!(graph.nodes[id("IVault")].kind, "interface");
        assert_eq!(graph.nodes[id("Vault")].kind, "class");
        let mut edges: Vec<(&str, &str, Relation)> = graph
            .edges
            .iter()
            .map(|&(a, b, r)| {
                (
                    graph.nodes[a].name.as_str(),
                    graph.nodes[b].name.as_str(),
                    r,
                )
            })
            .collect();
        edges.sort();
        for edge in [
            ("Bank", "Owned", Relation::Inherits),
            ("Bank", "Vault", Relation::Uses),
            ("Token", "IVault", Relation::Inherits),
            ("Token", "Vault", Relation::Inherits),
            ("Vault", "IVault", Relation::Inherits),
            ("Vault", "Owned", Relation::Inherits),
            ("VaultTest", "Vault", Relation::Uses),
        ] {
            assert!(edges.contains(&edge), "{edge:?} in {edges:?}");
        }
    }

    /// The rankings are of the project's own types: one in a folder of
    /// vendored code or of tests is in none of them, however much it is
    /// used — it is still a type of the graph, counted by those that use
    /// it. A project of nothing else ranks what it has.
    #[test]
    fn the_rankings_leave_out_vendored_code_and_tests() {
        let own = "pub struct Cart {\n    lines: Vec<Line>,\n    id: Id,\n}\npub struct Line;\n";
        let vendored = "pub struct Id;\npub struct Glyph {\n    id: Id,\n}\n\
                        pub struct Run {\n    id: Id,\n    glyph: Glyph,\n}\n";
        let fixture = "export interface Priced {}\nexport class Tea implements Priced {}\n\
                       export class Cup implements Priced {\n  holds?: Tea;\n}\n";
        let file = |rel: &str, source: &str, lang: &str| DocFile {
            rel: rel.into(),
            doc: String::new(),
            items: clew_core::apidoc::build_file(source, lang),
            terms: Vec::new(),
        };
        let graph = TypeGraph::build(
            Path::new("/p"),
            &[
                file("src/shop.rs", own, "rust"),
                file("vendor/text/src/lib.rs", vendored, "rust"),
                file("tests/fixtures/langs/a.ts", fixture, "typescript"),
            ],
            &StructureIndex::default(),
        );
        let names = |ids: Vec<usize>| -> Vec<&str> {
            ids.into_iter()
                .map(|id| graph.nodes[id].name.as_str())
                .collect()
        };
        let id = |name: &str| graph.nodes.iter().position(|n| n.name == name).expect(name);
        // The vendored `Id` is the most used of all, by the cart too.
        assert_eq!(graph.used_by(id("Id")), 3);
        assert_eq!(names(graph.most_referenced(10)), ["Line"]);
        assert_eq!(names(graph.most_dependent(10)), ["Cart"]);
        assert!(names(graph.most_derived(10)).is_empty());
        assert_eq!(graph.subtypes(id("Priced")), 2);
        // Nothing but fixtures: they are what there is to rank.
        let fixtures = TypeGraph::build(
            Path::new("/p"),
            &[file("tests/fixtures/langs/a.ts", fixture, "typescript")],
            &StructureIndex::default(),
        );
        let named = |ids: Vec<usize>| -> Vec<&str> {
            ids.into_iter()
                .map(|id| fixtures.nodes[id].name.as_str())
                .collect()
        };
        assert_eq!(named(fixtures.most_derived(10)), ["Priced"]);
        assert_eq!(named(fixtures.most_referenced(10)), ["Tea"]);
    }

    /// An edge goes through the members that name its other end: a
    /// struct's fields, an enum's variant, a class's field and method —
    /// each read off the member's own signature, a method told from a
    /// field by its brackets. A base is named by the declaration alone,
    /// and goes through none. A type says what its doc comment's first
    /// sentence does, and which of its name in its file it is.
    #[test]
    fn an_edge_goes_through_the_members_that_name_the_other_type() {
        let rust = "/// An order of the shop. It holds lines.\n\
                    pub struct Order {\n    /// Who placed it.\n    pub customer: Customer,\n\
                    \x20   pub billed: Option<Customer>,\n    pub lines: Vec<Line>,\n    status: Status,\n}\n\
                    pub enum Status {\n    Open,\n    Shipped(Shipment),\n}\n\
                    pub struct Customer;\npub struct Line;\npub struct Shipment;\n\
                    mod inner {\n    pub struct Line;\n}\n";
        let ts = "/** A cart of the shop. */\nexport class Cart extends Base {\n  lines: Line[] = [];\n\
                  \x20 total(rate: Rate): Line { return this.lines[0]; }\n}\n\
                  export class Base {}\nexport class Line {}\nexport class Rate {}\n";
        let file = |rel: &str, source: &str, lang: &str| DocFile {
            rel: rel.into(),
            doc: String::new(),
            items: clew_core::apidoc::build_file(source, lang),
            terms: Vec::new(),
        };
        let graph = TypeGraph::build(
            Path::new("/p"),
            &[
                file("src/shop.rs", rust, "rust"),
                file("web/cart.ts", ts, "typescript"),
            ],
            &StructureIndex::default(),
        );
        let id = |rel: &str, name: &str, ordinal: u32| {
            graph
                .nodes
                .iter()
                .position(|n| n.rel == rel && n.name == name && n.ordinal == ordinal)
                .unwrap_or_else(|| panic!("{rel} {name} {ordinal}: {:#?}", graph.nodes))
        };
        let (order, status, cart) = (
            id("src/shop.rs", "Order", 0),
            id("src/shop.rs", "Status", 0),
            id("web/cart.ts", "Cart", 0),
        );
        // What `from` goes through to reach the type named `to`, as a row
        // says its members.
        let through = |from: usize, to: &str| -> (Relation, Vec<String>) {
            let related = graph
                .leads_to(from)
                .find(|r| graph.nodes[r.other].name == to)
                .unwrap_or_else(|| panic!("no edge to {to}"));
            (
                related.relation,
                related
                    .through
                    .iter()
                    .map(|&m| graph.nodes[from].members[m as usize].said())
                    .collect(),
            )
        };
        assert_eq!(
            through(order, "Customer"),
            (
                Relation::Uses,
                vec!["customer".to_string(), "billed".into()]
            )
        );
        assert_eq!(through(order, "Status").1, ["status"]);
        assert_eq!(through(status, "Shipment").1, ["Shipped"]);
        assert_eq!(through(cart, "Line").1, ["lines", "total()"]);
        assert_eq!(through(cart, "Rate").1, ["total()"]);
        assert_eq!(through(cart, "Base"), (Relation::Inherits, Vec::new()));
        // The same edge from its other end, through the same members.
        let customer = id("src/shop.rs", "Customer", 0);
        let users: Vec<(usize, Vec<u32>)> = graph
            .led_from(customer)
            .map(|r| (r.other, r.through.to_vec()))
            .collect();
        assert_eq!(users, [(order, vec![0, 1])]);
        // A member opens where it is declared.
        assert_eq!(graph.nodes[order].members[0].line, 4);
        // Two types of one name in a file are told apart by their order.
        assert!(
            graph.nodes[id("src/shop.rs", "Line", 0)].line
                < graph.nodes[id("src/shop.rs", "Line", 1)].line
        );
        // What each says it is; a type with no comment says nothing.
        assert_eq!(
            graph.nodes[order].about().as_deref(),
            Some("An order of the shop. It holds lines.")
        );
        assert_eq!(
            graph.nodes[cart].about().as_deref(),
            Some("A cart of the shop.")
        );
        assert_eq!(graph.nodes[status].about(), None);
        // Found again from a map's node: its file, its line, its label.
        assert_eq!(
            graph.at(Path::new("/p/src/shop.rs"), 2, "Order"),
            Some(order)
        );
        assert_eq!(graph.at(Path::new("/p/src/shop.rs"), 3, "Order"), None);
    }

    fn item(name: &str, kind: &str, line: usize, signature: &str, refs: &[&str]) -> DocItem {
        DocItem {
            name: name.into(),
            kind: kind.into(),
            signature: signature.into(),
            doc: String::new(),
            line,
            public: true,
            children: Vec::new(),
            refs: refs.iter().map(|r| r.to_string()).collect(),
        }
    }

    /// A Python `TypeVar`'s or `NewType`'s name, a string, is not a type it
    /// extends (flask's `T_after_request = t.TypeVar("T_after_request",
    /// bound=…)` extended itself); a `NewType`'s supertype still is.
    #[test]
    fn a_python_type_variables_own_name_is_not_its_base() {
        let of = |sig: &str| inherited_names(sig, Some("python"));
        assert!(of("T_after_request = t.TypeVar(\"T_after_request\", bound=Callable)").is_empty());
        assert_eq!(of("UserId = NewType('UserId', int)"), ["int"]);
    }

    #[test]
    fn inherited_names_come_from_each_languages_declaration() {
        let of = |sig: &str, lang: &str| inherited_names(sig, Some(lang));
        assert_eq!(
            of(
                "export class Cart<T extends Base> extends Shop implements Priced, api.Sized {",
                "typescript"
            ),
            ["Shop", "Priced", "Sized"]
        );
        assert_eq!(
            of("class Order(Base, Mixin, metaclass=Meta):", "python"),
            ["Base", "Mixin"]
        );
        assert_eq!(
            of(
                "pub trait Shape: Drawable + Send where Self: Sized {",
                "rust"
            ),
            ["Drawable", "Send"]
        );
        assert_eq!(
            of("pub struct Point<T: Into<f64>> {", "rust"),
            Vec::<String>::new()
        );
        assert_eq!(
            of("class Circle : public Shape, private Named {", "cpp"),
            ["Shape", "Named"]
        );
        assert_eq!(of("class A extends B with C, D {", "dart"), ["B", "C", "D"]);
        // Kotlin's and C#'s bases after the `:` past the constructor.
        assert_eq!(
            of(
                "class Circle(val r: Double) : Shape(1, 2), Drawable { }",
                "kotlin"
            ),
            ["Shape", "Drawable"]
        );
        assert_eq!(of("object Unit : Shape()", "kotlin"), ["Shape"]);
        assert_eq!(
            of(
                "object Customers : UUIDTable(name = \"customer\")",
                "kotlin"
            ),
            ["UUIDTable"]
        );
        assert_eq!(
            of("class Del(b: Drawable) : Drawable by b", "kotlin"),
            ["Drawable"]
        );
        assert_eq!(of("interface A : B, C", "kotlin"), ["B", "C"]);
        assert_eq!(of("open class Shape", "kotlin"), Vec::<String>::new());
        assert_eq!(
            of("public class Circle : Shape, IDrawable", "csharp"),
            ["Shape", "IDrawable"]
        );
        assert_eq!(
            of("public record Point(int X, int Y) : IDrawable", "csharp"),
            ["IDrawable"]
        );
        assert_eq!(
            of("public class Repo<T> : IRepo<T> where T : class", "csharp"),
            ["IRepo"]
        );
        // Ruby's `<`, never a singleton class.
        assert_eq!(of("class Circle < Shape end", "ruby"), ["Shape"]);
        assert_eq!(of("class Sq < Geo::Shape end", "ruby"), ["Shape"]);
        assert_eq!(of("class Shape end", "ruby"), Vec::<String>::new());
        assert_eq!(of("class << self end", "ruby"), Vec::<String>::new());
        // Haskell's superclasses and derived classes; a method's context
        // after `where` is not the class's.
        assert_eq!(
            of(
                "class Eq a => Ord2 a where cmp :: Show b => a -> b",
                "haskell"
            ),
            ["Eq"]
        );
        assert_eq!(
            of("class (Eq a, Show a) => Ord3 a where", "haskell"),
            ["Eq", "Show"]
        );
        assert_eq!(
            of(
                "data Shape = Circle Double deriving (Show, Eq) deriving anyclass (ToJSON)",
                "haskell"
            ),
            ["Show", "Eq", "ToJSON"]
        );
        assert_eq!(
            of("newtype Age = Age Int deriving stock Show", "haskell"),
            ["Show"]
        );
        // Go's embedded types, and nothing else of its members.
        assert_eq!(
            of(
                "Admin struct { User; *Logger; shop.Base `json:\"base\"`; Level int; Name, Nick string }",
                "go"
            ),
            ["User", "Logger", "Base"]
        );
        assert_eq!(
            of(
                "ReadCloser interface { Reader; io.Closer; Close() error; ~int | ~string }",
                "go"
            ),
            ["Reader", "Closer"]
        );
        assert_eq!(of("Logger struct {}", "go"), Vec::<String>::new());
        // A Dart mixin's `on`; an extension's is no inheritance.
        assert_eq!(
            of("mixin Walker on Animal, Legs implements Mover {}", "dart"),
            ["Mover", "Animal", "Legs"]
        );
        assert_eq!(
            of("extension Shout on String", "dart"),
            Vec::<String>::new()
        );
    }

    /// Kotlin, C#, Ruby and Haskell types inherit as they say it, and a
    /// Kotlin class extends a Java one: the edges are drawn.
    #[test]
    fn kotlin_csharp_ruby_and_haskell_types_inherit_and_jvm_types_meet() {
        let file = |rel: &str, lang: &str, source: &str| DocFile {
            rel: rel.into(),
            doc: String::new(),
            items: clew_core::apidoc::build_file(source, lang),
            terms: Vec::new(),
        };
        let graph = TypeGraph::build(
            Path::new("/p"),
            &[
                file("src/Shape.java", "java", "public class Shape {}\n"),
                file(
                    "src/Circle.kt",
                    "kotlin",
                    "interface Drawable\nclass Circle(val r: Double) : Shape(), Drawable\n",
                ),
                file(
                    "Shapes.cs",
                    "csharp",
                    "public interface IArea {}\npublic class Base {}\npublic class Square : Base, IArea {}\n",
                ),
                file(
                    "lib/shapes.rb",
                    "ruby",
                    "class Polygon\nend\nclass Hexagon < Polygon\nend\n",
                ),
                file(
                    "shop/user.go",
                    "go",
                    "package shop\ntype User struct {\n\tName string\n}\ntype Admin struct {\n\tUser\n\tLevel int // its rank\n}\ntype Reader interface { Read() }\ntype ReadCloser interface {\n\tReader\n\tClose() error\n}\n",
                ),
                file(
                    "src/Shapes.hs",
                    "haskell",
                    "class HasArea a where\n  area :: a -> Double\nclass HasArea a => Solid a where\n  volume :: a -> Double\ndata Cube = Cube Double deriving anyclass (HasArea)\n",
                ),
            ],
            &StructureIndex::default(),
        );
        let edge = |from: &str, to: &str| {
            graph.edges.iter().any(|e| {
                graph.nodes[e.0].name == from
                    && graph.nodes[e.1].name == to
                    && e.2 == Relation::Inherits
            })
        };
        for (from, to) in [
            ("Circle", "Shape"),
            ("Circle", "Drawable"),
            ("Square", "Base"),
            ("Square", "IArea"),
            ("Hexagon", "Polygon"),
            ("Solid", "HasArea"),
            ("Cube", "HasArea"),
            ("Admin", "User"),
            ("ReadCloser", "Reader"),
        ] {
            assert!(edge(from, to), "{from} inherits {to}: {:?}", graph.edges);
        }
    }

    /// Dafny's classes, traits and datatypes extend traits — a datatype's
    /// stand before its `=` — and use the types their fields and
    /// constructors name, across the project's files.
    #[test]
    fn dafny_types_extend_traits_and_use_one_another() {
        let file = |rel: &str, source: &str| DocFile {
            rel: rel.into(),
            doc: String::new(),
            items: clew_core::apidoc::build_file(source, "dafny"),
            terms: Vec::new(),
        };
        let graph = TypeGraph::build(
            Path::new("/p"),
            &[
                file(
                    "shapes.dfy",
                    "module Shapes {\n  trait Shape {\n    function Area(): nat\n  }\n  trait Named extends Shape {\n    const name: string\n  }\n  datatype Point = Point(x: int, y: int)\n}\n",
                ),
                file(
                    "square.dfy",
                    "module Squares {\n  import opened Shapes\n  class Square extends Shape, Named {\n    var side: nat\n    var origin: Point\n    function Area(): nat { side * side }\n  }\n  datatype Tagged<T(==)> extends Named = Tagged(at: Point, tag: T)\n  newtype Small = n: int | 0 <= n < 8\n}\n",
                ),
            ],
            &StructureIndex::default(),
        );
        let edge = |from: &str, to: &str, relation: Relation| {
            graph.edges.iter().any(|e| {
                graph.nodes[e.0].name == from && graph.nodes[e.1].name == to && e.2 == relation
            })
        };
        for (from, to) in [
            ("Named", "Shape"),
            ("Square", "Shape"),
            ("Square", "Named"),
            ("Tagged", "Named"),
        ] {
            assert!(
                edge(from, to, Relation::Inherits),
                "{from} extends {to}: {:?}",
                graph.edges
            );
        }
        for from in ["Square", "Tagged"] {
            assert!(
                edge(from, "Point", Relation::Uses),
                "{from} uses Point: {:?}",
                graph.edges
            );
        }
        assert!(!edge("Tagged", "Point", Relation::Inherits));
        let names: Vec<&str> = graph.nodes.iter().map(|n| n.name.as_str()).collect();
        for name in ["Shape", "Named", "Point", "Square", "Tagged", "Small"] {
            assert!(names.contains(&name), "{name} in {names:?}");
        }
    }

    #[test]
    fn rust_trait_modifiers_preserve_supertrait_edges() {
        let source = "pub trait Base {}\n\
                      pub(crate) trait Restricted: Base {}\n\
                      pub unsafe trait Unsafe: Base {}\n\
                      pub trait Ordinary: Base {}\n";
        let items = clew_core::apidoc::build_file(source, "rust");
        let graph = TypeGraph::build(
            Path::new("/p"),
            &[DocFile {
                rel: "src/lib.rs".into(),
                doc: String::new(),
                items,
                terms: Vec::new(),
            }],
            &StructureIndex::default(),
        );
        assert_eq!(graph.inherits_count(), 3);
        assert!(graph.edges.iter().all(|e| e.2 == Relation::Inherits));
        let base = graph.nodes.iter().position(|n| n.name == "Base").unwrap();
        assert_eq!(graph.subtypes(base), 3);
        assert_eq!(graph.most_derived(8), [base]);
        for signature in [
            "pub(super) trait Child<T: Other>: Base<T> where T: Last",
            "pub(in crate::inner) unsafe trait Child<T: Other>: Base<T> where T: Last",
        ] {
            assert_eq!(
                inherited_names(signature, Some("rust")),
                ["Base"],
                "{signature}"
            );
        }
        assert!(inherited_names("pub(crate) struct Child<T: Base>", Some("rust")).is_empty());
        assert!(
            inherited_names(
                "pub(crate) trait Child<T: Base> where T: Other",
                Some("rust")
            )
            .is_empty()
        );
    }

    #[test]
    fn the_graph_resolves_refs_against_project_types_and_ranks_them() {
        let root = Path::new("/p");
        let files = vec![
            DocFile {
                doc: String::new(),
                rel: "src/model.rs".into(),
                items: vec![
                    item(
                        "Order",
                        "struct",
                        1,
                        "pub struct Order {",
                        &["Customer", "Vec", "OrderLine", "Order"],
                    ),
                    item(
                        "OrderLine",
                        "struct",
                        9,
                        "pub struct OrderLine {",
                        &["Product", "u32"],
                    ),
                    item(
                        "Customer",
                        "struct",
                        15,
                        "pub struct Customer {",
                        &["String"],
                    ),
                    item("Product", "struct", 20, "pub struct Product {", &[]),
                    item("Priced", "trait", 30, "pub trait Priced {", &["Money"]),
                    item("total", "function", 40, "pub fn total()", &["Order"]),
                ],
                terms: Vec::new(),
            },
            DocFile {
                doc: String::new(),
                rel: "src/money.rs".into(),
                items: vec![item("Money", "struct", 1, "pub struct Money(u64);", &[])],
                terms: Vec::new(),
            },
        ];
        let mut structure = StructureIndex::default();
        structure
            .by_type
            .entry("Product".into())
            .or_default()
            .traits
            .push("Priced".into());
        let g = TypeGraph::build(root, &files, &structure);
        let name = |id: usize| g.nodes[id].name.as_str();
        assert_eq!(g.node_count(), 6, "{:?}", g.nodes);
        assert_eq!(
            name(0),
            "Order",
            "by path (model.rs before money.rs) then line"
        );
        let money = g.nodes.iter().find(|n| n.name == "Money").unwrap();
        assert_eq!(money.file, Path::new("/p/src/money.rs"));
        let edges: Vec<(&str, &str, Relation)> = g
            .edges
            .iter()
            .map(|&(a, b, r)| (name(a), name(b), r))
            .collect();
        assert_eq!(
            edges,
            [
                ("Order", "OrderLine", Relation::Uses),
                ("Order", "Customer", Relation::Uses),
                ("OrderLine", "Product", Relation::Uses),
                ("Product", "Priced", Relation::Inherits),
                ("Priced", "Money", Relation::Uses),
            ],
            "{edges:?}"
        );
        assert_eq!(g.inherits_count(), 1);
        let order = g.nodes.iter().position(|n| n.name == "Order").unwrap();
        assert_eq!(g.fan_out(order), 2);
        let priced = g.nodes.iter().position(|n| n.name == "Priced").unwrap();
        assert_eq!(g.subtypes(priced), 1);
        // The most used: not `Priced`, which one type inherits and none
        // uses — it is a base type, ranked as one below.
        assert_eq!(g.used_by(priced), 0);
        assert_eq!((g.uses(order), g.uses(priced)), (2, 1));
        let product = g.nodes.iter().position(|n| n.name == "Product").unwrap();
        assert_eq!((g.fan_out(product), g.uses(product)), (1, 0));
        assert_eq!(
            g.most_referenced(8)
                .into_iter()
                .map(name)
                .collect::<Vec<_>>(),
            ["Customer", "Money", "OrderLine", "Product"]
        );
        assert_eq!(
            g.most_derived(8).into_iter().map(name).collect::<Vec<_>>(),
            ["Priced"]
        );
        assert_eq!(
            g.most_dependent(1)
                .into_iter()
                .map(name)
                .collect::<Vec<_>>(),
            ["Order"]
        );
        assert_eq!(g.layout_edges().len(), 5);
        assert!(TypeGraph::build(root, &[], &StructureIndex::default()).is_empty());
    }

    /// Same-named types: a name resolves within its language, to a kind it
    /// can mean (a Rust impl names a trait), in the same file, then the same
    /// folder — and past that draws no edge. A type local to a function is
    /// no node. Each case is one the type map got wrong on the clew repo.
    #[test]
    fn same_named_types_resolve_to_the_right_one_or_to_none() {
        let root = Path::new("/p");
        let file = |rel: &str, items: Vec<DocItem>| DocFile {
            doc: String::new(),
            rel: rel.into(),
            items,
            terms: Vec::new(),
        };
        let mut read_config = item("read_config", "function", 3, "fn read_config()", &[]);
        read_config.children = vec![item("Read", "type", 4, "type Read = u8;", &[])];
        let files = vec![
            file(
                "src/registry.rs",
                vec![
                    item("Platform", "enum", 1, "pub enum Platform {", &[]),
                    item("Entry", "struct", 9, "pub struct Entry {", &[]),
                ],
            ),
            file(
                "src/shell.rs",
                vec![
                    item("Platform", "trait", 1, "trait Platform {", &[]),
                    item("Native", "struct", 5, "struct Native;", &[]),
                ],
            ),
            file(
                "src/store.rs",
                vec![
                    item("Entry", "trait", 1, "pub trait Entry {", &[]),
                    item("Bookmark", "struct", 8, "pub struct Bookmark {", &["Entry"]),
                ],
            ),
            file(
                "src/imports.rs",
                vec![
                    read_config,
                    item("Reader", "struct", 20, "pub struct Reader {", &[]),
                ],
            ),
            file(
                "src/x/config.rs",
                vec![item("Config", "struct", 1, "pub struct Config {", &[])],
            ),
            file(
                "src/x/uses.rs",
                vec![item(
                    "UsesX",
                    "struct",
                    1,
                    "pub struct UsesX {",
                    &["Config"],
                )],
            ),
            file(
                "src/y/config.rs",
                vec![item("Config", "struct", 1, "pub struct Config {", &[])],
            ),
            file(
                "src/z/neither.rs",
                vec![item(
                    "UsesNeither",
                    "struct",
                    1,
                    "pub struct UsesNeither {",
                    &["Config"],
                )],
            ),
            file(
                "py/order.py",
                vec![item("Order", "class", 1, "class Order:", &[])],
            ),
            file(
                "src/order.rs",
                vec![
                    item("Order", "struct", 1, "pub struct Order {", &[]),
                    item("Invoice", "struct", 5, "pub struct Invoice {", &["Order"]),
                ],
            ),
        ];
        let mut structure = StructureIndex::default();
        for (ty, tr) in [
            ("Native", "Platform"),
            ("Bookmark", "Entry"),
            ("Reader", "Read"),
        ] {
            structure
                .by_type
                .entry(ty.into())
                .or_default()
                .traits
                .push(tr.into());
        }
        let g = TypeGraph::build(root, &files, &structure);
        assert!(
            !g.nodes.iter().any(|n| n.name == "Read"),
            "a function's local alias is no type of the project: {:?}",
            g.nodes
        );
        let label = |id: usize| format!("{}@{}", g.nodes[id].name, g.nodes[id].rel);
        let mut edges: Vec<(String, String, Relation)> = g
            .edges
            .iter()
            .map(|&(a, b, r)| (label(a), label(b), r))
            .collect();
        edges.sort();
        let want = |a: &str, b: &str, r: Relation| (a.to_string(), b.to_string(), r);
        assert_eq!(
            edges,
            [
                want(
                    "Bookmark@src/store.rs",
                    "Entry@src/store.rs",
                    Relation::Inherits
                ),
                want("Invoice@src/order.rs", "Order@src/order.rs", Relation::Uses),
                want(
                    "Native@src/shell.rs",
                    "Platform@src/shell.rs",
                    Relation::Inherits
                ),
                want(
                    "UsesX@src/x/uses.rs",
                    "Config@src/x/config.rs",
                    Relation::Uses
                ),
            ],
            "{edges:?}"
        );
    }

    /// Two Rust types named `Error`, one trait: the structure index says
    /// some `Error` implements it, not which, so neither is drawn as its
    /// subtype; a uniquely named type keeps its impls.
    #[test]
    fn same_named_rust_types_share_no_trait_impls() {
        let root = Path::new("/p");
        let file = |rel: &str, items: Vec<DocItem>| DocFile {
            doc: String::new(),
            rel: rel.into(),
            items,
            terms: Vec::new(),
        };
        let files = vec![
            file(
                "src/net.rs",
                vec![
                    item("Error", "struct", 1, "pub struct Error;", &[]),
                    item("Retryable", "trait", 3, "pub trait Retryable {", &[]),
                ],
            ),
            file(
                "src/db.rs",
                vec![item("Error", "struct", 1, "pub struct Error;", &[])],
            ),
            file(
                "src/io.rs",
                vec![item("Pipe", "struct", 1, "pub struct Pipe;", &[])],
            ),
        ];
        let mut structure = StructureIndex::default();
        for ty in ["Error", "Pipe"] {
            structure
                .by_type
                .entry(ty.into())
                .or_default()
                .traits
                .push("Retryable".into());
        }
        let g = TypeGraph::build(root, &files, &structure);
        let label = |id: usize| format!("{}@{}", g.nodes[id].name, g.nodes[id].rel);
        let edges: Vec<(String, String, Relation)> = g
            .edges
            .iter()
            .map(|&(a, b, r)| (label(a), label(b), r))
            .collect();
        assert_eq!(
            edges,
            [(
                "Pipe@src/io.rs".to_string(),
                "Retryable@src/net.rs".to_string(),
                Relation::Inherits
            )],
            "{edges:?}"
        );
    }

    /// An Elixir module is a type by what it holds — a struct, a protocol,
    /// a behaviour, a `@behaviour` it takes on — its own type `t` being the
    /// module, and a `defimpl`
    /// gives a type its protocol wherever it is written; a Ruby module is
    /// a type where a class mixes it in; an Erlang record names another by
    /// `#name{}` and a type by `name()`, and a type that only renames its
    /// record is the record.
    /// Swift's types: a class, struct, enum, actor and protocol are nodes;
    /// what a declaration conforms to is inherited, and so is what an
    /// extension conforms the type it extends to — written in another
    /// file, too. The extension itself is no node.
    #[test]
    fn swift_types_conform_where_declared_and_in_extensions() {
        let file = |rel: &str, source: &str| DocFile {
            rel: rel.into(),
            doc: String::new(),
            items: clew_core::apidoc::build_file(source, "swift"),
            terms: Vec::new(),
        };
        let files = [
            file(
                "Sources/Shop/Item.swift",
                "public protocol Priced {\n    var price: Int { get }\n}\n\npublic struct Item: Priced {\n    public var price: Int\n}\n\npublic class Cart {\n    var items: [Item] = []\n}\n\nactor Ledger {}\n",
            ),
            file(
                "Sources/Shop/Cart+Priced.swift",
                "extension Cart: Priced, CustomStringConvertible {\n    public var price: Int { 0 }\n    public var description: String { \"\" }\n}\n",
            ),
        ];
        let graph = TypeGraph::build(Path::new("/p"), &files, &StructureIndex::default());
        let mut nodes: Vec<(&str, &str)> = graph
            .nodes
            .iter()
            .map(|n| (n.name.as_str(), n.kind.as_str()))
            .collect();
        nodes.sort();
        assert_eq!(
            nodes,
            [
                ("Cart", "class"),
                ("Item", "struct"),
                ("Ledger", "class"),
                ("Priced", "interface"),
            ]
        );
        let mut edges: Vec<(&str, &str, Relation)> = graph
            .edges
            .iter()
            .map(|&(a, b, r)| {
                (
                    graph.nodes[a].name.as_str(),
                    graph.nodes[b].name.as_str(),
                    r,
                )
            })
            .collect();
        edges.sort();
        assert_eq!(
            edges,
            [
                ("Cart", "Item", Relation::Uses),
                ("Cart", "Priced", Relation::Inherits),
                ("Item", "Priced", Relation::Inherits),
            ]
        );
    }

    #[test]
    fn elixir_modules_ruby_mixins_and_erlang_records_are_types() {
        let file = |rel: &str, source: &str, lang: &str| DocFile {
            rel: rel.into(),
            doc: String::new(),
            items: clew_core::apidoc::build_file(source, lang),
            terms: Vec::new(),
        };
        let files = [
            file(
                "lib/shop/line.ex",
                "defmodule Shop.Line do\n  defstruct [:cents]\n\n  \
                 @type t :: %__MODULE__{cents: non_neg_integer()}\nend\n",
                "elixir",
            ),
            file(
                "lib/shop/order.ex",
                "defmodule Shop.Order do\n  alias Shop.Line\n\n  @behaviour Shop.Sellable\n\n  \
                 defstruct lines: []\n\n  @type t :: %__MODULE__{lines: [Line.t()]}\n\n  \
                 def new, do: %__MODULE__{}\nend\n",
                "elixir",
            ),
            file(
                "lib/shop/priced.ex",
                "defprotocol Shop.Priced do\n  def price(item)\nend\n\n\
                 defimpl Shop.Priced, for: Shop.Order do\n  def price(_order), do: 1\nend\n",
                "elixir",
            ),
            file(
                "lib/shop/sellable.ex",
                "defmodule Shop.Sellable do\n  @callback sell(term()) :: :ok\nend\n",
                "elixir",
            ),
            file(
                "lib/shop/pricing.ex",
                "defmodule Shop.Pricing do\n  def total(order), do: order\nend\n",
                "elixir",
            ),
            // Plug's shape: a module of functions that is one of a
            // behaviour's, with no struct of its own.
            file(
                "lib/shop/stall.ex",
                "defmodule Shop.Stall do\n  @moduledoc false\n  @behaviour Shop.Sellable\n\n  \
                 @impl true\n  def sell(_item), do: :ok\nend\n",
                "elixir",
            ),
            // Another `Line`: `Shop.Order`'s is the one its alias names.
            file(
                "lib/billing/line.ex",
                "defmodule Billing.Line do\n  defstruct [:id]\nend\n",
                "elixir",
            ),
            file(
                "lib/shop/priced.rb",
                "module Shop\n  module Priced\n    def expensive?\n      price > 100\n    end\n  \
                 end\nend\n",
                "ruby",
            ),
            file(
                "lib/shop/cart.rb",
                "module Shop\n  class Cart\n    include Priced\n    include Comparable\n\n    \
                 def price\n      1\n    end\n  end\nend\n",
                "ruby",
            ),
            file(
                "include/shop.hrl",
                "-record(line, {cents :: integer()}).\n\
                 -record(order, {lines = [] :: [#line{}], total :: money()}).\n\
                 -type order() :: #order{}.\n-type money() :: integer().\n",
                "erlang",
            ),
        ];
        let graph = TypeGraph::build(Path::new("/p"), &files, &StructureIndex::default());
        let mut nodes: Vec<(&str, &str)> = graph
            .nodes
            .iter()
            .map(|n| (n.name.as_str(), n.kind.as_str()))
            .collect();
        nodes.sort();
        assert_eq!(
            nodes,
            [
                ("Billing.Line", "struct"),
                ("Cart", "class"),
                ("Priced", "mixin"),
                ("Shop.Line", "struct"),
                ("Shop.Order", "struct"),
                ("Shop.Priced", "interface"),
                ("Shop.Sellable", "interface"),
                ("Shop.Stall", "module"),
                ("line", "struct"),
                ("money", "type"),
                ("order", "struct"),
            ]
        );
        let mut edges: Vec<(&str, &str, Relation)> = graph
            .edges
            .iter()
            .map(|&(a, b, r)| {
                (
                    graph.nodes[a].name.as_str(),
                    graph.nodes[b].name.as_str(),
                    r,
                )
            })
            .collect();
        edges.sort();
        assert_eq!(
            edges,
            [
                ("Cart", "Priced", Relation::Inherits),
                ("Shop.Order", "Shop.Line", Relation::Uses),
                ("Shop.Order", "Shop.Priced", Relation::Inherits),
                ("Shop.Order", "Shop.Sellable", Relation::Inherits),
                ("Shop.Stall", "Shop.Sellable", Relation::Inherits),
                ("order", "line", Relation::Uses),
                ("order", "money", Relation::Uses),
            ]
        );
    }

    /// A Lua table made a class is a type, its functions written apart
    /// from it its members: by `T.__index = T` and `setmetatable(…, {
    /// __index = Base })`, by middleclass's `class('B', A)` and
    /// `A:subclass('C')`, by LuaLS's `---@class D : A` — each inheriting
    /// what it names, in another file too.
    #[test]
    fn lua_tables_made_classes_are_types() {
        let file = |rel: &str, source: &str| DocFile {
            rel: rel.into(),
            doc: String::new(),
            items: clew_core::apidoc::build_file(source, "lua"),
            terms: Vec::new(),
        };
        let files = [
            file(
                "shop/a.lua",
                include_str!("../../crates/clew-core/tests/fixtures/langs/a.lua"),
            ),
            file(
                "shop/shapes.lua",
                "local class = require(\"middleclass\")\nlocal Item = require(\"shop.a\").Item\n\n\
                 local Shape = class(\"Shape\")\nfunction Shape:initialize(n) self.n = n end\n\n\
                 local Square = class(\"Square\", Shape)\nlocal Circle = Shape:subclass(\"Circle\")\n\n\
                 ---@class Gift : Item\nlocal Gift = setmetatable({}, Item)\n\n\
                 return { Shape = Shape, Square = Square, Circle = Circle, Gift = Gift }\n",
            ),
        ];
        let graph = TypeGraph::build(Path::new("/p"), &files, &StructureIndex::default());
        let mut nodes: Vec<(&str, &str)> = graph
            .nodes
            .iter()
            .map(|n| (n.name.as_str(), n.kind.as_str()))
            .collect();
        nodes.sort();
        assert_eq!(
            nodes,
            [
                ("Cart", "class"),
                ("Circle", "class"),
                ("Food", "class"),
                ("Gift", "class"),
                ("Item", "class"),
                ("Shape", "class"),
                ("Square", "class"),
                ("TestCart", "class"),
            ],
            "{nodes:?}"
        );
        let item = graph.nodes.iter().find(|n| n.name == "Item").unwrap();
        let members: Vec<&str> = item.members.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(members, ["new", "total"]);
        let mut edges: Vec<(&str, &str, Relation)> = graph
            .edges
            .iter()
            .map(|&(a, b, r)| {
                (
                    graph.nodes[a].name.as_str(),
                    graph.nodes[b].name.as_str(),
                    r,
                )
            })
            .filter(|e| e.2 == Relation::Inherits)
            .collect();
        edges.sort();
        assert_eq!(
            edges,
            [
                ("Circle", "Shape", Relation::Inherits),
                ("Food", "Item", Relation::Inherits),
                ("Gift", "Item", Relation::Inherits),
                ("Square", "Shape", Relation::Inherits),
            ]
        );
    }
}
