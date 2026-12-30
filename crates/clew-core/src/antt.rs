//! AnTT, the proof language of Rattle
//! (<https://github.com/anthropics/rattle>): what Clew reads of an `.antt`
//! file that its grammar does not say by itself.
//!
//! A file is a module, named by where it lies: `specs/Sizes.antt` of the
//! crate `tree` is `Rattle.tree.specs.Sizes`, a file of an AnTT library
//! `std/List.antt` is `std.List`. It begins with what it takes from other
//! modules (`from std.List use map`, `use Rattle.core.specs.Text.Utf8 as
//! utf8`) and goes on with declarations: a name and its type
//! (`larger : ℕ → ℕ → ℕ`), then the equations that define it; `data` and
//! `record` types; and the modules it holds (`mod Lemmas`, a file or a
//! folder beside it). A term is a flat run of words to the grammar, since
//! what is an operator depends on what is in scope.

/// The colours of an AnTT file. What a name is depends on its scope, so a
/// name goes by its spelling, as in the grammar's own query: a type's begins
/// with a capital (or is one of ℕ ℤ ℚ ℝ), an operator's has no letter. Then
/// what stands around it says more: what a declaration names, and the module
/// a line takes names from.
///
/// Of two patterns for one node the later wins, and takes the earlier one's
/// other captures with it: a pattern that names two nodes keeps both only
/// where no later pattern names either. So a word named for another's sake
/// is named in the style it has anyway (`@keyword.let`, `@operator.is`).
pub const HIGHLIGHTS: &str = r#"
(name) @variable

([(name) (projection)] @type
 (#match? @type "^\\.?[A-Zℕℤℚℝ]"))
((name) @operator
 (#not-match? @operator "\\w|[[:lower:][:upper:]«'ℕℤℚℝℓ]"))
((projection) @property
 (#not-match? @property "^\\.[A-Zℕℤℚℝ]"))

(signature
  name: (name) @function.definition
  (#not-match? @function.definition "^[A-Zℕℤℚℝ]"))
(ruleset_declaration name: (name) @function.definition)
(data_declaration name: (name) @type)
(record_declaration name: (name) @type)
(module_declaration name: (name) @module)
(mod_declaration name: (name) @module)

; The module a line takes names from, or takes whole: the first name of
; the line, past the words it begins with (`from std.List use map`,
; `pub use Rattle.core.specs.Text.Utf8 as utf8`). What a `from` line lists
; after its `use` are items.
(use_declaration . (keyword) . (name) @module)
(use_declaration . (keyword) . (qualified_name head: (name) @module))
(use_declaration . (keyword) . (qualified_name (projection) @module))
(use_declaration . (keyword) . (keyword) . (name) @module)
(use_declaration . (keyword) . (keyword) . (qualified_name head: (name) @module))
(use_declaration . (keyword) . (keyword) . (qualified_name (projection) @module))
(use_declaration . (keyword) . (keyword) . (keyword) . (name) @module)
(use_declaration . (keyword) . (keyword) . (keyword) . (qualified_name head: (name) @module))
(use_declaration . (keyword) . (keyword) . (keyword) . (qualified_name (projection) @module))
(use_declaration . (keyword) . (keyword) . (keyword) . (keyword) . (name) @module)
(use_declaration . (keyword) . (keyword) . (keyword) . (keyword) . (qualified_name head: (name) @module))
(use_declaration . (keyword) . (keyword) . (keyword) . (keyword) . (qualified_name (projection) @module))

[(numeral) (byte)] @number
(text) @string
[(comment) (block_comment)] @comment
[(hole) "{!" "!}"] @punctuation.special

(keyword) @keyword
(sort) @type.builtin
(sign) @operator

; After `let`, `instance` is a mark.
((keyword) @keyword.let . (name) @keyword . (name)
 (#eq? @keyword.let "let")
 (#eq? @keyword "instance"))

; The name an equation defines: `larger` of `larger x y = …`.
((clause . (name) @function (sign) @operator.is)
 (#eq? @operator.is "=")
 (#not-match? @function "^[A-Zℕℤℚℝ]"))

["(" ")" "{" "}" "[" "]" "⦃" "⦄"] @punctuation.bracket
["." "," ";"] @punctuation.delimiter
"#;

/// The outline: what a file declares. A name with its type
/// (`larger : ℕ → ℕ → ℕ`) is a definition — a constructor in a `data`
/// type's block and a field in a `record`'s, each first, so it is that
/// before it is a definition — then the types themselves, the modules a
/// file holds, and its rule sets.
pub const TAGS: &str = r#"
(data_declaration body: (block (signature name: (name) @name) @definition.constructor))
(record_declaration body: (block (signature name: (name) @name) @definition.field))
(signature name: (name) @name) @definition.function
(data_declaration name: (name) @name) @definition.inductive
(record_declaration name: (name) @name) @definition.struct
(module_declaration name: (name) @name) @definition.module
(mod_declaration name: (name) @name) @definition.module
(ruleset_declaration name: (name) @name) @definition.constant
"#;

use tree_sitter::Node;

use crate::imports::RawImport;

/// Compiled so that the language has an import model
/// ([`crate::imports::import_query`]): the lines themselves are read by
/// [`imports`].
pub const IMPORT_QUERY: &str = "(use_declaration) @import";

/// The most imports read of one file, and the longest path kept, as for
/// every language ([`crate::imports`]).
const MAX_IMPORTS: usize = 10_000;

/// The text of `node`.
fn text<'a>(node: Node, src: &'a str) -> &'a str {
    src.get(node.byte_range()).unwrap_or("")
}

/// Whether a declaration says `word` among its own words: the `where` of
/// `mod proofs ⦃t : T⦄ where`, the `pub` of `pub mod Lemmas`.
fn says(decl: Node, word: &str, src: &str) -> bool {
    let mut cursor = decl.walk();
    decl.children(&mut cursor)
        .any(|c| c.kind() == "keyword" && text(c, src) == word)
}

/// The lines of a definition for the outline: where it is declared, and
/// what it runs over. A name's type is one declaration to the grammar and
/// each equation after it another (`larger : ℕ → ℕ → ℕ`, then
/// `larger x y = …`): a definition is its type and the equations that
/// follow, comments between them aside, up to the next declaration.
pub fn shape(def: Node) -> (usize, Option<(usize, usize)>) {
    let first = def.start_position().row + 1;
    let mut last = def.end_position().row + 1;
    if def.kind() == "signature" {
        let mut next = def.next_named_sibling();
        while let Some(node) = next {
            match node.kind() {
                "clause" => last = node.end_position().row + 1,
                "comment" | "block_comment" => {}
                _ => break,
            }
            next = node.next_named_sibling();
        }
    }
    (first, Some((first, last.max(first))))
}

/// The module a `use` line takes names from, or takes whole: `a.b` of
/// `from a.b use c, d`, `a.b.c` of `use a.b.c as d`, and of the older
/// spellings `use a.b.{c, d}` and `use a.b.*`. `None` for a line that
/// begins at no name (`use (a.b t).{c}`).
fn used_module(line: Node, src: &str) -> Option<String> {
    let mut cursor = line.walk();
    let mut children = line.children(&mut cursor);
    children.find(|c| c.kind() == "keyword" && matches!(text(*c, src), "from" | "use"))?;
    let module = children.next()?;
    if !matches!(module.kind(), "name" | "qualified_name") {
        return None;
    }
    let path = text(module, src);
    let path = path.strip_suffix(".*").unwrap_or(path);
    (!path.is_empty() && path.len() <= crate::imports::MAX_RUST_IMPORT_LEN)
        .then(|| path.to_string())
}

/// What a file takes from other modules, and the modules it holds.
///
/// A `use` line names a module by its whole path (`from std.List use map`,
/// `use Rattle.core.specs.Text.Utf8 as utf8`), or by a path that begins at
/// a module the file itself holds (`pub from File use *`). `mod B`, with no
/// `where`, says that the file `B.antt` beside this one (or below it, in the
/// folder named as this file) is a module of it: a declaration
/// ([`RawImport::is_mod_decl`]), as Rust's `mod b;` is. A `mod … where`
/// line names the file itself, or a block of it, and takes nothing.
pub fn imports(root: Node, src: &str) -> Vec<RawImport> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if out.len() >= MAX_IMPORTS {
            break;
        }
        let line = node.start_position().row + 1;
        match node.kind() {
            "use_declaration" => {
                if let Some(module) = used_module(node, src) {
                    out.push(RawImport {
                        module,
                        line,
                        is_mod_decl: false,
                    });
                }
                continue;
            }
            "mod_declaration" if !says(node, "where", src) => {
                if let Some(name) = node.child_by_field_name("name") {
                    out.push(RawImport {
                        module: text(name, src).to_string(),
                        line,
                        is_mod_decl: true,
                    });
                }
                continue;
            }
            // A header's lines stand at a file's top and in the blocks of
            // the modules it holds: no term is looked into.
            "source_file" | "block" | "mod_declaration" | "module_declaration"
            | "mutual_declaration" => {}
            _ => continue,
        }
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        stack.extend(children.into_iter().rev());
    }
    out
}

/// The file that makes a folder an AnTT library.
pub const PROJECT_FILE: &str = "antt-project.json";

/// The file a folder's own module is in: `src/Lib.antt` is the library's
/// root, `src/A/Lib.antt` its module `A`.
pub const FOLDER_MODULE: &str = "Lib.antt";

/// What an `antt-project.json` says of its library
/// ([`clew_protocol::AnttLibrary`]): its name, the folder its modules are
/// in (`src` where it names none) and the libraries it mounts. `None` for
/// one with no name, which no module can be named through.
pub fn library(text: &str) -> Option<clew_protocol::AnttLibrary> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let name = json.get("name")?.as_str()?.trim().to_string();
    if name.is_empty() {
        return None;
    }
    let src = json
        .get("src")
        .and_then(|s| s.as_str())
        .unwrap_or("src")
        .to_string();
    let mut mounts: Vec<(String, String)> = json
        .get("mounts")
        .and_then(|m| m.as_object())
        .into_iter()
        .flatten()
        .filter_map(|(name, folder)| Some((name.clone(), folder.as_str()?.to_string())))
        .collect();
    mounts.sort();
    Some(clew_protocol::AnttLibrary { name, src, mounts })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::{HIGHLIGHT_NAMES, highlight_lines};

    const SAMPLE: &str = include_str!("../tests/fixtures/langs/a.antt");

    /// The outline of an AnTT file: each definition — its signature, with
    /// the clauses under it as its body — a `data` type with what builds
    /// it, a record with its fields, an axiom, and a module that is a file
    /// of its own; what a module with no name holds is listed as the
    /// file's.
    #[test]
    fn the_outline_names_what_an_antt_file_defines() {
        let located = crate::outline::extract_located(SAMPLE, "antt");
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
                (6, "module", "Rates"),
                (9, "function", "price"),
                (13, "function", "sum"),
                (17, "inductive", "Kind"),
                (18, "constructor", "one"),
                (18, "constructor", "two"),
                (19, "constructor", "many"),
                (21, "struct", "Cart"),
                (22, "field", "items"),
                (24, "field", "total"),
                (26, "function", "most"),
                (29, "function", "IsTotal"),
            ]
        );
        let of = |name: &str| located.iter().find(|l| l.symbol.name == name).unwrap();
        assert_eq!(of("price").body, Some((9, 10)));
        assert_eq!(of("sum").body, Some((13, 15)), "every clause of it");
        assert_eq!(of("Kind").body, Some((17, 19)));
        assert_eq!(of("Cart").body, Some((21, 24)));
        assert_eq!(of("most").body, Some((26, 26)), "nothing defines it");
        // The `--` lines above are its doc; a block comment is none.
        let symbols = crate::outline::extract(SAMPLE, "antt");
        let docs = crate::docs::extract(SAMPLE, "antt", &symbols);
        let doc = |line: usize| docs.get(&line).map(String::as_str);
        assert_eq!(doc(9), Some("A line's price, in hundredths."));
        assert_eq!(doc(13), None);
        assert_eq!(doc(24), Some("What the items come to."));
        assert_eq!(doc(17), None);
    }

    /// What an AnTT file takes from elsewhere: the module each `from … use`
    /// and each `use` names, and the modules it says are files of its own
    /// (`mod B`) — inside a module written in the file too, which is
    /// itself no import.
    #[test]
    fn an_antt_file_takes_modules_by_their_paths() {
        let taken = |src: &str| -> Vec<(usize, String, bool)> {
            crate::imports::imports_of(src, "antt")
                .into_iter()
                .map(|r| (r.line, r.module, r.is_mod_decl))
                .collect()
        };
        let one = |line: usize, module: &str, held: bool| (line, module.to_string(), held);
        assert_eq!(
            taken(SAMPLE),
            [
                one(2, "Prim.Native.Nat", false),
                one(3, "std.List", false),
                one(4, "Rattle.shop.specs.Rates", false),
                one(6, "Rates", true),
            ]
        );
        let nested = "\
mod Inner where
  from a.b use c
  pub mod Held
  pub use d.e as f
  pub from g.h use i, j
-- from x.y use z
";
        assert_eq!(
            taken(nested),
            [
                one(2, "a.b", false),
                one(3, "Held", true),
                one(4, "d.e", false),
                one(5, "g.h", false),
            ]
        );
    }

    /// A library's project file gives its name, where its modules are —
    /// `src` where it says nothing — and the libraries it gives names to;
    /// one with no name is no library.
    #[test]
    fn a_project_file_names_its_library() {
        let word = |s: &str| s.to_string();
        assert_eq!(
            library(r#"{"name": "std"}"#),
            Some(clew_protocol::AnttLibrary {
                name: word("std"),
                src: word("src"),
                mounts: Vec::new(),
            })
        );
        assert_eq!(
            library(
                r#"{"name": "fx", "src": ".", "mounts": {"native": "../native", "base": "../lib", "odd": 3}}"#
            ),
            Some(clew_protocol::AnttLibrary {
                name: word("fx"),
                src: word("."),
                mounts: vec![
                    (word("base"), word("../lib")),
                    (word("native"), word("../native")),
                ],
            })
        );
        for none in ["{}", r#"{"name": " "}"#, r#"{"name": 3}"#, "not json", ""] {
            assert_eq!(library(none), None, "{none}");
        }
    }

    /// AnTT is drawn in its parts: its words, a module's path after `from`
    /// and `use`, a type (a name with a capital, a set's sign), what a
    /// signature declares and the clause that defines it, its signs,
    /// numbers and both comments.
    #[test]
    fn antt_is_drawn_in_its_parts() {
        let words: Vec<(String, &'static str)> = highlight_lines(SAMPLE, Some("antt"))
            .into_iter()
            .flat_map(|l| l.spans)
            .filter(|(t, _)| !t.trim().is_empty())
            .map(|(t, s)| {
                (
                    t.trim().to_string(),
                    s.map_or("-", |i| HIGHLIGHT_NAMES[i as usize]),
                )
            })
            .collect();
        let styles = |word: &str| -> Vec<&'static str> {
            words
                .iter()
                .filter(|(t, _)| t == word)
                .map(|(_, s)| *s)
                .collect()
        };
        let style = |word: &str| *styles(word).first().unwrap_or_else(|| panic!("no {word}"));
        for keyword in [
            "from", "use", "as", "pub", "mod", "abbrev", "data", "record", "where", "axiom", "Type",
        ] {
            assert_eq!(style(keyword), "keyword", "{keyword}");
        }
        // A module's path, and what is taken from it.
        assert_eq!(style("Prim"), "module");
        assert_eq!(style(".Native"), "module");
        assert_eq!(style("std"), "module");
        assert_eq!(styles("List")[0], "type", "taken from the module");
        assert_eq!(style("map"), "variable");
        assert_eq!(styles("Rates"), ["module"], "a module that is a file");
        // A definition: where it is declared, where it is defined, where
        // it is used.
        assert_eq!(
            styles("price"),
            ["function.definition", "function", "variable"]
        );
        assert_eq!(style("Kind"), "type");
        assert_eq!(style("one"), "function.definition");
        assert_eq!(style("ℕ"), "type");
        assert_eq!(style("→"), "operator");
        assert_eq!(style("≡"), "operator");
        assert_eq!(style("0"), "number");
        assert_eq!(style("-- What a cart's lines come to."), "comment");
        assert_eq!(style("{- Every line's price, added up. -}"), "comment");
    }
}
