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
    if lean.len() > MAX_TERM_BYTES {
        return None;
    }
    let tokens = lex::lex(lean)?;
    if tokens.is_empty() {
        return None;
    }
    let tree = parse::parse(&tokens)?;
    // A chain (`a + b + c + …`) nests without the reader calling itself.
    if parse::deeper_than(&tree, parse::MAX_DEPTH) {
        return None;
    }
    let mut taken = std::collections::HashSet::new();
    sugar::names(&tree, &mut taken);
    let tree = sugar::Sugar { taken }.term(tree);
    tex::pieces(&tree)
}

/// A hypothesis's names (`x y`, `h₁`) as TeX.
pub fn names(names: &[String]) -> Option<String> {
    tex::label(names)
}

#[cfg(test)]
mod tests;
