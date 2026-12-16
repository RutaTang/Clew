//! Lean terms set as mathematics: the text Lean prints for a goal, or
//! writes in a statement, turned into TeX — `∑ i ∈ Finset.range (n + 1), i`
//! into a sum with its limits, `x / 2` into a fraction, `Real.sqrt x` into
//! a root — for the reader to whom Lean's notation is the hard part.
//!
//! A term is read by Lean's own rules ([`lex`], [`parse`]), rewritten
//! where mathematics has its own notation ([`sugar`]) and printed
//! ([`tex`]). A term any step does not know — a tactic block, an operator
//! in no table — gives `None`, and is shown as Lean wrote it: a formula
//! that reads well and means something else is worse than none.
//!
//! [`statement`] reads what a declaration states from its source, in the
//! parts a goal has.

use std::collections::{BTreeSet, HashSet};

use crate::leanproof::Goal;

mod decl;
mod lex;
mod parse;
mod sugar;
mod tex;

pub use decl::{Statement, statement};
pub use tex::Piece;

/// Longest term read: far past what a line of a goal holds.
const MAX_TERM_BYTES: usize = 8 * 1024;

/// The Lean term `lean` as TeX, in pieces a line may be broken between
/// (each stands alone; set one after another they are the formula).
/// `None` when it is not a term this module reads.
pub fn term(lean: &str) -> Option<Vec<String>> {
    Some(pieces(lean)?.into_iter().map(|piece| piece.tex).collect())
}

/// [`term`], each piece with the rank of the break before it.
pub fn pieces(lean: &str) -> Option<Vec<Piece>> {
    pieces_where(lean, &[])
}

/// [`pieces`], where `defined` names things known to be defined
/// ([`heads`]), not variables: each is set upright, as mathematics sets a
/// name — `add N.zero n` with `add` and `N.zero` upright, `n` slanted.
/// Read from the term alone, `N.zero` was something asked of a variable
/// `N`, set half slanted and half upright, and `N.succ n` was `N + 1`
/// applied to `n`.
pub fn pieces_where(lean: &str, defined: &[String]) -> Option<Vec<Piece>> {
    if lean.len() > MAX_TERM_BYTES {
        return None;
    }
    let mut tokens = lex::lex(lean)?;
    if tokens.is_empty() {
        return None;
    }
    let mut tree = parse::parse(&tokens)?;
    // A name the term itself binds is its variable, whatever else has it.
    let mut known: HashSet<String> = defined.iter().cloned().collect();
    if !known.is_empty() {
        let mut bound = HashSet::new();
        sugar::bound(&tree, &mut bound);
        known.retain(|name| !bound.contains(name));
    }
    // A namespace named by one letter reads as a variable until it is
    // marked as none.
    let mut marked = false;
    for token in &mut tokens {
        if let lex::Tok::Ident(name) = &mut token.tok
            && let Some((root, _)) = name.strip_prefix('@').unwrap_or(name).split_once('.')
            && root.chars().count() == 1
            && known.contains(root)
        {
            name.insert(0, sugar::DEFINED);
            marked = true;
        }
    }
    if marked {
        tree = parse::parse(&tokens)?;
    }
    // A chain (`a + b + c + …`) nests without the reader calling itself.
    if parse::deeper_than(&tree, parse::MAX_DEPTH) {
        return None;
    }
    let mut taken = std::collections::HashSet::new();
    sugar::names(&tree, &mut taken);
    let tree = sugar::Sugar { taken }.term(tree);
    tex::pieces(&tree, known)
}

/// The names `lean` speaks of by their first part — `add`, and the `N` of
/// `N.zero` — that can be told for a definition's ([`pieces_where`]): a
/// word, or one capital letter. A small letter reads as a function's name
/// either way (`f(x)`), and so does one with a number (`u₁`).
pub fn heads(lean: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if lean.len() > MAX_TERM_BYTES {
        return out;
    }
    for token in lex::lex(lean).into_iter().flatten() {
        let lex::Tok::Ident(name) = token.tok else {
            continue;
        };
        let name = name.strip_prefix('@').unwrap_or(&name);
        let root = name.split('.').next().unwrap_or(name);
        let mut chars = root.chars();
        let told = match (chars.next(), chars.next()) {
            (Some(one), None) => one.is_ascii_uppercase(),
            _ => root.chars().filter(|c| c.is_ascii_alphabetic()).count() >= 2,
        };
        if told && !root.contains('✝') {
            out.insert(root.to_string());
        }
    }
    out
}

/// The names of `goal` that are defined: a goal lists every variable it
/// speaks of, so what it does not list is none. One capital letter only
/// where it is a type or a namespace here (`n : N`, `N.zero`): Mathlib's
/// `X`, the variable of a polynomial, is defined too, and is written as
/// the variable it stands for.
pub fn defined_in(goal: &Goal) -> Vec<String> {
    let locals: HashSet<&str> = goal
        .hyps
        .iter()
        .flat_map(|(names, _)| names.iter().map(String::as_str))
        .collect();
    let texts = || {
        goal.hyps
            .iter()
            .map(|(_, ty)| ty.as_str())
            .chain([goal.target.as_str()])
    };
    let mut heads: BTreeSet<String> = BTreeSet::new();
    for text in texts() {
        heads.extend(self::heads(text));
    }
    heads.retain(|head| {
        !locals.contains(head.as_str())
            && (head.chars().count() > 1
                || goal.hyps.iter().any(|(_, ty)| ty.trim() == head)
                || texts().any(|text| asked(text, head)))
    });
    heads.into_iter().collect()
}

/// Whether `lean` has something of the namespace `root`: `root.name`.
fn asked(lean: &str, root: &str) -> bool {
    lex::lex(lean).into_iter().flatten().any(|token| {
        matches!(&token.tok, lex::Tok::Ident(name)
            if name.split_once('.').is_some_and(|(first, _)| first == root))
    })
}

/// A hypothesis's names (`x y`, `h₁`) as TeX.
pub fn names(names: &[String]) -> Option<String> {
    tex::label(names)
}

#[cfg(test)]
mod tests;
