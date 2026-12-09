//! A Lean term read into a tree, grouped as Lean groups it: each operator
//! at the precedence its declaration gives it. What the reader does not
//! know — a tactic block, a `match`, an operator not in its tables — fails
//! the whole term.

use super::lex::{Decorated, Tok, Token};

/// How a binder's names are bracketed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Bracket {
    None,
    Paren,
    Brace,
    Inst,
    Strict,
}

/// Names bound together, with the type they are given.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Group {
    pub names: Vec<Expr>,
    pub bracket: Bracket,
    pub ty: Option<Expr>,
}

/// What follows a binder's names, before the comma.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Extra {
    None,
    /// `∀ x ∈ s,` `∃ δ > 0,`: the relation and what the name is held to.
    Pred(&'static str, Box<Expr>),
    /// `∑ x in s,` `∫ x in s,` `∀ᶠ x in l,`.
    In(Box<Expr>),
    /// `∫ x in a..b,`.
    Range(Box<Expr>, Box<Expr>),
}

/// What binds: a quantifier, a function, or an operator taken over a
/// family.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Binder {
    Forall,
    Exists,
    ExistsUnique,
    Fun,
    Sum,
    Prod,
    /// `∑'`, `∏'`: over an infinite family.
    TSum,
    TProd,
    Integral,
    /// `∫⁻`.
    LIntegral,
    Union,
    Inter,
    Sup,
    Inf,
    DirectSum,
    /// `∀ᶠ x in l,`.
    Eventually,
    /// `∃ᶠ x in l,`.
    Frequently,
    /// `∀ᵐ x ∂μ,`.
    AlmostAll,
    Sigma,
    Pi,
    /// `¬∃`: made by [`super::sugar`].
    NotExists,
}

/// A fenced term.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Fence {
    Abs,
    Norm,
    Floor,
    Ceil,
    /// `⟦x⟧`.
    Quot,
    /// `⁅x, y⁆`.
    Lie,
    /// `⟪x, y⟫`.
    Inner,
}

/// A prefix operator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Prefix {
    Not,
    Neg,
    /// `↑`, `⇑`, `↥`: a value read in a wider type.
    Coe,
    Sqrt,
    /// `#s`.
    Card,
    /// `!b`.
    BNot,
    /// `⋃₀`.
    SUnion,
    /// `⋂₀`.
    SInter,
}

/// A term.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Expr {
    Ident(String),
    Num(String),
    Str(String),
    /// `⋯`: what Lean left out.
    Dots,
    /// `_`.
    Hole,
    /// `·`.
    Cdot,
    App(Box<Expr>, Vec<Expr>),
    /// An infix operator of [`INFIX`], by its symbol.
    Bin(&'static str, Box<Expr>, Box<Expr>),
    /// `xs[i]`, `R⟦X⟧`: a term, the bracket straight after it, and
    /// what the bracket holds.
    Index(Box<Expr>, &'static str, Vec<Expr>),
    /// A decorated operator, with its bracket's argument.
    Deco(Decorated, Option<Box<Expr>>, Box<Expr>, Box<Expr>),
    /// `a ≡ b [MOD n]`, with which `MOD`.
    Mod(Box<Expr>, Box<Expr>, String, Box<Expr>),
    Pre(Prefix, Box<Expr>),
    /// `n !`.
    Fact(Box<Expr>),
    /// A term with marks above the line after it, as TeX.
    Sup(Box<Expr>, String),
    /// A term with marks under the line after it, as TeX.
    Sub(Box<Expr>, String),
    Proj(Box<Expr>, String),
    Paren(Box<Expr>),
    Tuple(Vec<Expr>),
    /// `(e : T)`.
    Ascribe(Box<Expr>, Box<Expr>),
    /// `⟨a, b⟩`.
    Anon(Vec<Expr>),
    /// `[a, b]`, `![a, b]`, `#[a, b]`, by the opening bracket.
    List(&'static str, Vec<Expr>),
    /// `{a, b}`.
    Set(Vec<Expr>),
    /// `{x | p}`, `{x ∈ s | p}`, and the subtype `{x // p}`.
    SetOf {
        group: Box<Group>,
        extra: Extra,
        pred: Box<Expr>,
    },
    Fence(Fence, Vec<Expr>),
    Bind {
        binder: Binder,
        groups: Vec<Group>,
        extra: Extra,
        body: Box<Expr>,
        /// `∂μ` after an integral's body, or after `∀ᵐ`'s name.
        measure: Option<Box<Expr>>,
    },
    If {
        name: Option<String>,
        cond: Box<Expr>,
        then: Box<Expr>,
        els: Box<Expr>,
    },
    /// `f^[n]`.
    Iter(Box<Expr>, Box<Expr>),
    /// `𝓝[s] a`, `𝓝[≠] a`: the filter's set, or the relation that names
    /// it, and the point.
    NhdsWithin(Result<Box<Expr>, &'static str>, Box<Expr>),
    /// What [`super::sugar`] makes of a term mathematics has its own way
    /// of writing. Never read from Lean.
    Known(Known),
}

/// A term set as mathematics sets it, not as Lean applies it.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Known {
    /// `Set.Icc a b`: an interval, each end open or closed, or missing.
    Interval {
        open_left: bool,
        open_right: bool,
        from: Option<Box<Expr>>,
        to: Option<Box<Expr>>,
    },
    /// `Real.sin x`: a function with a name of its own in TeX.
    Func(&'static str, Box<Expr>),
    /// `Nat.gcd a b`: the same, of several arguments.
    Call(&'static str, Vec<Expr>),
    Binom(Box<Expr>, Box<Expr>),
    Exp(Box<Expr>),
    /// `Real.logb b x`.
    LogBase(Box<Expr>, Box<Expr>),
    /// `deriv f`, and `deriv f x`.
    Deriv(Box<Expr>, Option<Box<Expr>>),
    /// `Tendsto (fun x => e) (𝓝 a) …`: the limit of `body` as `var` goes
    /// to `to`, from one side when `side` says which.
    Lim {
        var: Box<Expr>,
        to: Box<Expr>,
        side: Option<&'static str>,
        body: Box<Expr>,
    },
    /// `f '' s`, and `f ⁻¹' s` when `pre`.
    Image {
        pre: bool,
        f: Box<Expr>,
        s: Box<Expr>,
    },
    /// `(x : α)` where it binds — before `→` or `×` — its type shown.
    Typed(Box<Expr>, Box<Expr>),
    /// The p-adic numbers or integers: the set's letter, and `p`.
    Padic(&'static str, Box<Expr>),
}

/// An infix operator: its symbol, its precedence, and whether it groups
/// to the right.
pub(super) struct Infix {
    pub sym: &'static str,
    pub prec: u32,
    pub right: bool,
}

const fn left(sym: &'static str, prec: u32) -> Infix {
    Infix {
        sym,
        prec,
        right: false,
    }
}

const fn right(sym: &'static str, prec: u32) -> Infix {
    Infix {
        sym,
        prec,
        right: true,
    }
}

/// Lean's and Mathlib's infix operators, each at the precedence its
/// declaration gives it (read from their sources). Operators that take
/// neither side at their own level are entered as grouping to the left:
/// Lean writes no chain of them without brackets.
pub(super) const INFIX: &[Infix] = &[
    left("↔", 20),
    left("<->", 20),
    right("→", 25),
    right("->", 25),
    right("⟶", 10),
    right("≅", 10),
    right("≌", 10),
    right("⥤", 26),
    left("⊣", 15),
    right("∨", 30),
    right("\\/", 30),
    left("||", 30),
    right("∧", 35),
    right("/\\", 35),
    left("&&", 35),
    right("×", 35),
    right("×'", 35),
    right("⇨", 60),
    right("⊕", 30),
    left("⧸", 35),
    left("=", 50),
    left("≠", 50),
    left("!=", 50),
    left("==", 50),
    left("<", 50),
    left(">", 50),
    left("≤", 50),
    left("<=", 50),
    left("≥", 50),
    left(">=", 50),
    left("∈", 50),
    left("∉", 50),
    left("⊆", 50),
    left("⊂", 50),
    left("⊇", 50),
    left("⊃", 50),
    left("≈", 50),
    left("≡", 50),
    left("∣", 50),
    left("⋖", 50),
    left("⩿", 50),
    left("≺", 50),
    left("≼", 50),
    left("≪", 50),
    left("⟂", 50),
    left("∥", 50),
    left("~", 50),
    left("≃", 25),
    right("↪", 25),
    right("::", 67),
    left("++", 65),
    left("on", 2),
    left("+", 65),
    left("-", 65),
    left("∪", 65),
    left("∩", 70),
    left("\\", 70),
    left("*", 70),
    left("/", 70),
    left("%", 70),
    left("⊔", 68),
    left("⊓", 69),
    right("•", 73),
    right("∘", 90),
    right("^", 80),
    right("×ˢ", 82),
    left("∆", 100),
    right("⊗", 70),
    right("≫", 80),
    right("⋙", 80),
    right("◁", 81),
    left("▷", 81),
    left("''", 80),
    left("⁻¹'", 80),
    // `f <| x`: `f` applied to all that follows.
    right("<|", 10),
    right("≪≫", 80),
    left("⊨", 51),
    left("⤳", 300),
    // Written by `super::sugar` for a relation denied: Lean has no symbol
    // for them, and the reader meets none.
    left("≮", 50),
    left("≰", 50),
    left("≯", 50),
    left("≱", 50),
    left("∤", 50),
    left("⊈", 50),
];

/// The infix operator written `sym`.
pub(super) fn infix(sym: &str) -> Option<&'static Infix> {
    INFIX.iter().find(|op| op.sym == sym)
}

/// The relations a binder's name may be held to: `∀ x ∈ s,` `∃ δ > 0,`.
const BINDER_PREDS: &[&str] = &["∈", "∉", "⊆", "⊂", "⊇", "⊃", "<", "≤", ">", "≥", "≠"];

/// Words Lean keeps for itself: none is a name, and most start what this
/// reader does not read.
const KEYWORDS: &[&str] = &[
    "fun", "if", "then", "else", "in", "with", "let", "have", "show", "from", "match", "do", "by",
    "at", "calc", "nomatch", "open", "suffices", "this", "where",
];

/// Precedence of a term that stands alone (a name, a bracket), and of an
/// application.
pub(super) const MAX: u32 = 1024;
pub(super) const LEAD: u32 = 1022;

struct Parser<'a> {
    toks: &'a [Token],
    at: usize,
    /// How deep the reading is: a term nested without end is given up on
    /// before the stack is.
    depth: usize,
}

/// `toks` as one term, or `None` when they are not one this reader reads.
/// How deep a term may nest. What reads, rewrites and prints a term
/// calls itself once a level, on whatever thread asked: a term deeper
/// than any written by hand is refused before it can run a stack out.
pub(super) const MAX_DEPTH: usize = 48;

/// Whether `e` nests deeper than `limit` levels.
pub(super) fn deeper_than(e: &Expr, limit: usize) -> bool {
    let Some(limit) = limit.checked_sub(1) else {
        return true;
    };
    let any = |items: &[Expr]| items.iter().any(|e| deeper_than(e, limit));
    let group = |g: &Group| any(&g.names) || g.ty.as_ref().is_some_and(|t| deeper_than(t, limit));
    let extra = |x: &Extra| match x {
        Extra::None => false,
        Extra::Pred(_, e) | Extra::In(e) => deeper_than(e, limit),
        Extra::Range(a, b) => deeper_than(a, limit) || deeper_than(b, limit),
    };
    match e {
        Expr::Ident(_) | Expr::Num(_) | Expr::Str(_) | Expr::Dots | Expr::Hole | Expr::Cdot => {
            false
        }
        Expr::App(head, args) => deeper_than(head, limit) || any(args),
        Expr::Bin(_, a, b) | Expr::Iter(a, b) | Expr::Ascribe(a, b) => {
            deeper_than(a, limit) || deeper_than(b, limit)
        }
        Expr::Deco(_, arg, a, b) => {
            arg.as_ref().is_some_and(|arg| deeper_than(arg, limit))
                || deeper_than(a, limit)
                || deeper_than(b, limit)
        }
        Expr::Mod(a, b, _, n) => {
            deeper_than(a, limit) || deeper_than(b, limit) || deeper_than(n, limit)
        }
        Expr::Pre(_, a)
        | Expr::Fact(a)
        | Expr::Sup(a, _)
        | Expr::Sub(a, _)
        | Expr::Proj(a, _)
        | Expr::Paren(a) => deeper_than(a, limit),
        Expr::Tuple(items)
        | Expr::Anon(items)
        | Expr::List(_, items)
        | Expr::Set(items)
        | Expr::Fence(_, items) => any(items),
        Expr::Index(a, _, items) => deeper_than(a, limit) || any(items),
        Expr::SetOf {
            group: g,
            extra: x,
            pred,
        } => group(g) || extra(x) || deeper_than(pred, limit),
        Expr::Bind {
            groups,
            extra: x,
            body,
            measure,
            ..
        } => {
            groups.iter().any(group)
                || extra(x)
                || deeper_than(body, limit)
                || measure.as_ref().is_some_and(|m| deeper_than(m, limit))
        }
        Expr::If {
            cond, then, els, ..
        } => deeper_than(cond, limit) || deeper_than(then, limit) || deeper_than(els, limit),
        Expr::NhdsWithin(within, at) => {
            within.as_ref().is_ok_and(|w| deeper_than(w, limit)) || deeper_than(at, limit)
        }
        // Made here only round a name.
        Expr::Known(_) => false,
    }
}

pub(super) fn parse(toks: &[Token]) -> Option<Expr> {
    let mut p = Parser {
        toks,
        at: 0,
        depth: 0,
    };
    let e = p.expr(0)?;
    (p.at == toks.len()).then_some(e)
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at).map(|t| &t.tok)
    }

    fn peek_at(&self, ahead: usize) -> Option<&Tok> {
        self.toks.get(self.at + ahead).map(|t| &t.tok)
    }

    fn sym(&self) -> Option<&'static str> {
        match self.peek() {
            Some(Tok::Sym(s)) => Some(s),
            _ => None,
        }
    }

    fn is(&self, sym: &str) -> bool {
        self.sym() == Some(sym)
    }

    fn word(&self, word: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(w)) if w == word)
    }

    fn eat(&mut self, sym: &str) -> Option<()> {
        self.is(sym).then(|| self.at += 1)
    }

    fn eat_word(&mut self, word: &str) -> Option<()> {
        self.word(word).then(|| self.at += 1)
    }

    /// The token here stands straight against the one before it.
    fn attached(&self) -> bool {
        self.toks.get(self.at).is_some_and(|t| !t.space_before)
    }

    /// A term whose operators all bind at `min` or tighter.
    fn expr(&mut self, min: u32) -> Option<Expr> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        let e = self.expr_inner(min);
        self.depth -= 1;
        e
    }

    fn expr_inner(&mut self, min: u32) -> Option<Expr> {
        let mut lhs = self.unary()?;
        loop {
            match self.peek() {
                Some(Tok::Sym(s)) => {
                    let Some(op) = infix(s) else { break };
                    if op.prec < min {
                        break;
                    }
                    self.at += 1;
                    let rhs = self.expr(if op.right { op.prec } else { op.prec + 1 })?;
                    lhs = if op.sym == "≡" && self.is("[") && self.modulus().is_some() {
                        let kind = self.modulus()?;
                        self.at += 2;
                        let n = self.expr(0)?;
                        self.eat("]")?;
                        Expr::Mod(Box::new(lhs), Box::new(rhs), kind, Box::new(n))
                    } else if op.sym == "<|" {
                        // As Lean reads it: `f a <| x` is `f a (x)`.
                        let arg = Expr::Paren(Box::new(rhs));
                        match lhs {
                            Expr::App(head, mut args) => {
                                args.push(arg);
                                Expr::App(head, args)
                            }
                            head => Expr::App(Box::new(head), vec![arg]),
                        }
                    } else {
                        Expr::Bin(op.sym, Box::new(lhs), Box::new(rhs))
                    };
                }
                Some(Tok::Deco(op)) => {
                    if op.prec < min {
                        break;
                    }
                    let op = op.clone();
                    self.at += 1;
                    let arg = match op.bracket {
                        true => {
                            let arg = self.expr(0)?;
                            self.eat("]")?;
                            Some(Box::new(arg))
                        }
                        false => None,
                    };
                    let rhs = self.expr(if op.right { op.prec } else { op.prec + 1 })?;
                    lhs = Expr::Deco(op, arg, Box::new(lhs), Box::new(rhs));
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    /// `[MOD` and its like, when that is what is here.
    fn modulus(&self) -> Option<String> {
        match self.peek_at(1) {
            Some(Tok::Ident(w)) if matches!(w.as_str(), "MOD" | "ZMOD" | "PMOD" | "SMOD") => {
                Some(w.clone())
            }
            _ => None,
        }
    }

    /// A prefix operator's term, a binder's, or an application.
    fn unary(&mut self) -> Option<Expr> {
        let prefix = |p: &mut Self, op: Prefix, min: u32| {
            p.at += 1;
            Some(Expr::Pre(op, Box::new(p.expr(min)?)))
        };
        match self.sym() {
            Some("¬") => prefix(self, Prefix::Not, 40),
            Some("!") => prefix(self, Prefix::BNot, 40),
            Some("-") => prefix(self, Prefix::Neg, 75),
            Some("√") => prefix(self, Prefix::Sqrt, 100),
            Some("∀") => self.bind(Binder::Forall),
            Some("∃") => self.bind(Binder::Exists),
            Some("∃!") => self.bind(Binder::ExistsUnique),
            Some("λ") => self.bind(Binder::Fun),
            Some("∑") => self.bind(Binder::Sum),
            Some("∏") => self.bind(Binder::Prod),
            Some("∑'") => self.bind(Binder::TSum),
            Some("∏'") => self.bind(Binder::TProd),
            Some("∫") => self.bind(Binder::Integral),
            Some("∫⁻") => self.bind(Binder::LIntegral),
            Some("⋃") => self.bind(Binder::Union),
            Some("⋂") => self.bind(Binder::Inter),
            Some("⨆") => self.bind(Binder::Sup),
            Some("⨅") => self.bind(Binder::Inf),
            Some("⨁") => self.bind(Binder::DirectSum),
            Some("∀ᶠ") => self.bind(Binder::Eventually),
            Some("∃ᶠ") => self.bind(Binder::Frequently),
            Some("∀ᵐ") => self.bind(Binder::AlmostAll),
            Some("Σ") => self.bind(Binder::Sigma),
            Some("Π") => self.bind(Binder::Pi),
            Some("∑ᶠ") => self.bind(Binder::TSum),
            Some("∏ᶠ") => self.bind(Binder::TProd),
            _ if self.word("fun") => self.bind(Binder::Fun),
            _ if self.word("if") => self.conditional(),
            _ => self.application(),
        }
    }

    /// `if c then a else b`, and `if h : c then a else b`.
    fn conditional(&mut self) -> Option<Expr> {
        self.at += 1;
        let name = match (self.peek(), self.peek_at(1)) {
            (Some(Tok::Ident(h)), Some(Tok::Sym(":"))) => {
                let h = h.clone();
                self.at += 2;
                Some(h)
            }
            _ => None,
        };
        let cond = self.expr(0)?;
        self.eat_word("then")?;
        let then = self.expr(0)?;
        self.eat_word("else")?;
        let els = self.expr(0)?;
        Some(Expr::If {
            name,
            cond: Box::new(cond),
            then: Box::new(then),
            els: Box::new(els),
        })
    }

    /// A term and the terms it is applied to.
    fn application(&mut self) -> Option<Expr> {
        let head = self.argument()?;
        let mut args = Vec::new();
        while self.starts_argument() {
            // A function written out is the last argument, and runs on.
            if self.word("fun") || self.is("λ") {
                args.push(self.bind(Binder::Fun)?);
                break;
            }
            args.push(self.argument()?);
        }
        Some(match args.is_empty() {
            true => head,
            false => Expr::App(Box::new(head), args),
        })
    }

    /// Whether an argument starts here.
    fn starts_argument(&self) -> bool {
        let Some(token) = self.toks.get(self.at) else {
            return false;
        };
        match &token.tok {
            Tok::Ident(w) => !KEYWORDS.contains(&w.as_str()) || w == "fun",
            Tok::Num(_) | Tok::Str(_) => true,
            Tok::Sym(s) => match *s {
                "(" | "{" | "⟨" | "⌊" | "⌈" | "⟦" | "⁅" | "⟪" | "![" | "#[" | "↑" | "⇑" | "↥"
                | "⋯" | "·" | "λ" => true,
                // `[MOD n]` closes a congruence; another `[` opens a list.
                "[" => self.modulus().is_none(),
                // A bar opens a term only where one cannot be closing:
                // after a blank, straight against what it holds.
                "|" | "‖" => token.space_before && !token.space_after,
                "#" => token.space_before && !token.space_after,
                _ => false,
            },
            _ => false,
        }
    }

    /// One argument: a term that stands alone, with what is written
    /// straight after it — fields, raised and lowered marks, `!`.
    fn argument(&mut self) -> Option<Expr> {
        let mut e = self.primary()?;
        loop {
            match self.peek() {
                Some(Tok::Field(name)) => {
                    let name = name.clone();
                    self.at += 1;
                    for field in name.split('.') {
                        e = match e {
                            // A name's own fields stay in the name.
                            Expr::Ident(base)
                                if base.starts_with(|c: char| c.is_alphabetic() || c == '_') =>
                            {
                                Expr::Ident(format!("{base}.{field}"))
                            }
                            e => Expr::Proj(Box::new(e), field.to_string()),
                        };
                    }
                }
                Some(Tok::Sup(marks)) => {
                    let marks = marks.clone();
                    self.at += 1;
                    e = Expr::Sup(Box::new(e), marks);
                }
                Some(Tok::Sub(marks)) => {
                    let marks = marks.clone();
                    self.at += 1;
                    e = Expr::Sub(Box::new(e), marks);
                }
                Some(Tok::Sym("!")) => {
                    self.at += 1;
                    e = Expr::Fact(Box::new(e));
                }
                // `xs[i]`, `R[X]`, `R⟦X⟧`: what stands straight against
                // a term is asked of it.
                Some(Tok::Sym(open @ ("[" | "⟦"))) if self.attached() => {
                    let open = *open;
                    self.at += 1;
                    let items = self.items(if open == "[" { "]" } else { "⟧" })?;
                    if items.is_empty() {
                        return None;
                    }
                    // `xs[i]?`, `xs[i]!`: how a missing one is met.
                    if self.attached() && (self.is("?") || self.is("!")) {
                        self.at += 1;
                    }
                    e = Expr::Index(Box::new(e), open, items);
                }
                Some(Tok::Sym("^[")) if self.attached() => {
                    self.at += 1;
                    let n = self.expr(0)?;
                    self.eat("]")?;
                    e = Expr::Iter(Box::new(e), Box::new(n));
                }
                // `⟪x, y⟫_ℝ`: the field an inner product is over.
                Some(Tok::Ident(sub))
                    if self.attached()
                        && sub.len() > 1
                        && sub.starts_with('_')
                        && matches!(e, Expr::Fence(Fence::Inner, _)) =>
                {
                    let over = Expr::Ident(sub[1..].to_string());
                    self.at += 1;
                    e = Expr::App(Box::new(Expr::Ident("⟪⟫_".into())), vec![e, over]);
                }
                _ => return Some(e),
            }
        }
    }

    /// A term that stands alone.
    fn primary(&mut self) -> Option<Expr> {
        let token = self.toks.get(self.at)?;
        let (tok, bare) = (token.tok.clone(), token.space_after);
        self.at += 1;
        match tok {
            Tok::Ident(w) if w == "_" => Some(Expr::Hole),
            Tok::Ident(w) if KEYWORDS.contains(&w.as_str()) => None,
            // `ℚ_[p]`, `ℤ_[p]`: the p-adic numbers and integers.
            Tok::Ident(w) if (w == "ℚ_" || w == "ℤ_") && self.is("[") && !bare => {
                self.at += 1;
                let p = self.expr(0)?;
                self.eat("]")?;
                let of = if w == "ℚ_" {
                    "\\mathbb{Q}"
                } else {
                    "\\mathbb{Z}"
                };
                Some(Expr::Known(Known::Padic(of, Box::new(p))))
            }
            // `𝓝[s] a`: the neighbourhoods of `a` within `s`.
            Tok::Ident(w) if w == "𝓝" && self.is("[") && !bare => {
                self.at += 1;
                let within = match (self.sym(), self.peek_at(1)) {
                    (Some(rel), Some(Tok::Sym("]"))) if BINDER_PREDS.contains(&rel) => {
                        self.at += 1;
                        Err(rel)
                    }
                    _ => Ok(Box::new(self.expr(0)?)),
                };
                self.eat("]")?;
                let at = self.argument()?;
                Some(Expr::NhdsWithin(within, Box::new(at)))
            }
            Tok::Ident(w) => Some(Expr::Ident(w)),
            Tok::Num(n) => Some(Expr::Num(n)),
            Tok::Str(s) => Some(Expr::Str(s)),
            Tok::Sym(s) => match s {
                "⋯" => Some(Expr::Dots),
                "·" => Some(Expr::Cdot),
                "↑" | "⇑" | "↥" => Some(Expr::Pre(Prefix::Coe, Box::new(self.argument()?))),
                "#" => Some(Expr::Pre(Prefix::Card, Box::new(self.argument()?))),
                "⋃₀" => Some(Expr::Pre(Prefix::SUnion, Box::new(self.argument()?))),
                "⋂₀" => Some(Expr::Pre(Prefix::SInter, Box::new(self.argument()?))),
                "(" => self.paren(),
                "{" => self.brace(),
                "⟨" => Some(Expr::Anon(self.items("⟩")?)),
                "[" => Some(Expr::List("[", self.items("]")?)),
                "![" => Some(Expr::List("![", self.items("]")?)),
                "#[" => Some(Expr::List("#[", self.items("]")?)),
                "!![" => self.matrix(),
                "|" => self.fence(Fence::Abs, "|"),
                "‖" => self.fence(Fence::Norm, "‖"),
                "⌊" => self.fence(Fence::Floor, "⌋"),
                "⌈" => self.fence(Fence::Ceil, "⌉"),
                "⟦" => self.fence(Fence::Quot, "⟧"),
                "⁅" => self.fence(Fence::Lie, "⁆"),
                "⟪" => self.fence(Fence::Inner, "⟫"),
                _ => None,
            },
            _ => None,
        }
    }

    /// After `!![`: a matrix, its rows parted by `;` and each row's
    /// entries by `,` — a list of rows, each a tuple.
    fn matrix(&mut self) -> Option<Expr> {
        let mut rows = Vec::new();
        if self.eat("]").is_some() {
            return Some(Expr::List("!![", rows));
        }
        loop {
            let mut row = Vec::new();
            loop {
                row.push(self.expr(0)?);
                if self.eat(",").is_none() {
                    break;
                }
            }
            rows.push(Expr::Tuple(row));
            if self.eat(";").is_none() {
                break;
            }
        }
        self.eat("]")?;
        Some(Expr::List("!![", rows))
    }

    fn fence(&mut self, fence: Fence, close: &str) -> Option<Expr> {
        // A bar straight after a bar opens another: `||a| - |b||`.
        if self.is(close) && matches!(close, "|" | "‖") {
            let first = self.expr(0)?;
            self.eat(close)?;
            return Some(Expr::Fence(fence, vec![first]));
        }
        Some(Expr::Fence(fence, self.items(close)?))
    }

    /// Terms with commas between them, up to `close`.
    fn items(&mut self, close: &str) -> Option<Vec<Expr>> {
        let mut items = Vec::new();
        if self.eat(close).is_some() {
            return Some(items);
        }
        loop {
            items.push(self.expr(0)?);
            if self.eat(",").is_none() {
                break;
            }
        }
        self.eat(close)?;
        Some(items)
    }

    /// After `(`: a bracketed term, a tuple, `(e : T)`, or `()`.
    fn paren(&mut self) -> Option<Expr> {
        if self.eat(")").is_some() {
            return Some(Expr::Tuple(Vec::new()));
        }
        // `(↑)`: the coercion itself, as a function.
        if matches!(self.sym(), Some("↑" | "⇑" | "↥")) && self.peek_at(1) == Some(&Tok::Sym(")"))
        {
            self.at += 2;
            return Some(Expr::Ident("↑".into()));
        }
        let first = self.expr(0)?;
        if self.eat(":").is_some() {
            let ty = self.expr(0)?;
            self.eat(")")?;
            return Some(Expr::Ascribe(Box::new(first), Box::new(ty)));
        }
        if self.is(",") {
            let mut items = vec![first];
            while self.eat(",").is_some() {
                items.push(self.expr(0)?);
            }
            self.eat(")")?;
            return Some(Expr::Tuple(items));
        }
        self.eat(")")?;
        Some(Expr::Paren(Box::new(first)))
    }

    /// After `{`: a set of members, a set of all `x` with a property, or a
    /// subtype. A structure written out (`{ x := 1 }`) is not read.
    fn brace(&mut self) -> Option<Expr> {
        if self.eat("}").is_some() {
            return Some(Expr::Set(Vec::new()));
        }
        // `{x | p}`, `{x : T | p}`, `{x ∈ s | p}`, `{x // p}`: told from a
        // set of members by the bar after the first term.
        let from = self.at;
        if let Some((group, extra)) = self.set_binder() {
            // A subtype is the set of what has the property: read alike.
            if self.is("//") || self.is("|") {
                self.at += 1;
                let pred = self.expr(0)?;
                self.eat("}")?;
                return Some(Expr::SetOf {
                    group: Box::new(group),
                    extra,
                    pred: Box::new(pred),
                });
            }
        }
        self.at = from;
        Some(Expr::Set(self.items("}")?))
    }

    /// What a set of all `x` with a property binds: a name or a pattern,
    /// with its type or what it is held to.
    fn set_binder(&mut self) -> Option<(Group, Extra)> {
        let name = self.pattern()?;
        let mut group = Group {
            names: vec![name],
            bracket: Bracket::None,
            ty: None,
        };
        let mut extra = Extra::None;
        if self.eat(":").is_some() {
            group.ty = Some(self.expr(0)?);
        } else if let Some(rel) = self.sym().filter(|s| BINDER_PREDS.contains(s)) {
            self.at += 1;
            extra = Extra::Pred(rel, Box::new(self.expr(51)?));
        }
        Some((group, extra))
    }

    /// What a binder may bind in one place: a name, `_`, or a pattern in
    /// brackets.
    fn pattern(&mut self) -> Option<Expr> {
        match self.peek()? {
            Tok::Ident(w) if w == "_" => {
                self.at += 1;
                Some(Expr::Hole)
            }
            Tok::Ident(w) if !KEYWORDS.contains(&w.as_str()) => {
                let w = w.clone();
                self.at += 1;
                Some(Expr::Ident(w))
            }
            Tok::Sym("⟨") => {
                self.at += 1;
                Some(Expr::Anon(self.items("⟩")?))
            }
            Tok::Sym("(") => {
                self.at += 1;
                let items = self.items(")")?;
                (items.len() > 1).then_some(Expr::Tuple(items))
            }
            _ => None,
        }
    }

    /// A binder: its names, what they are held to, and its body.
    fn bind(&mut self, binder: Binder) -> Option<Expr> {
        self.at += 1;
        let mut groups: Vec<Group> = Vec::new();
        let mut extra = Extra::None;
        loop {
            let open = match self.sym() {
                Some("(") => Some((Bracket::Paren, ")")),
                Some("{") => Some((Bracket::Brace, "}")),
                Some("[") => Some((Bracket::Inst, "]")),
                Some("⦃") => Some((Bracket::Strict, "⦄")),
                _ => None,
            };
            if let Some((bracket, close)) = open {
                let from = self.at;
                self.at += 1;
                match self.bracketed(bracket, close) {
                    Some(group) => groups.push(group),
                    // Not names with a type: a pattern, `(a, b)`.
                    None => {
                        self.at = from;
                        let pattern = self.pattern()?;
                        groups.push(Group {
                            names: vec![pattern],
                            bracket: Bracket::None,
                            ty: None,
                        });
                    }
                }
                continue;
            }
            match self.peek() {
                Some(Tok::Ident(w)) if !KEYWORDS.contains(&w.as_str()) => {}
                Some(Tok::Sym("⟨")) => {}
                _ => break,
            }
            let name = self.pattern()?;
            match groups.last_mut() {
                Some(last) if last.bracket == Bracket::None && last.ty.is_none() => {
                    last.names.push(name)
                }
                _ => groups.push(Group {
                    names: vec![name],
                    bracket: Bracket::None,
                    ty: None,
                }),
            }
        }
        if groups.is_empty() {
            return None;
        }
        // What the bare names are given or held to.
        if self.eat(":").is_some() {
            let ty = self.expr(0)?;
            groups.last_mut().filter(|g| g.bracket == Bracket::None)?.ty = Some(ty);
        } else if let Some(rel) = self.sym().filter(|s| BINDER_PREDS.contains(s)) {
            self.at += 1;
            extra = Extra::Pred(rel, Box::new(self.expr(51)?));
        }
        // `∫ x in a..b,` and, the name's type given, `∫ x : ℝ in a..b,`.
        if matches!(extra, Extra::None) && self.eat_word("in").is_some() {
            let over = self.expr(51)?;
            extra = match self.eat("..") {
                Some(()) => Extra::Range(Box::new(over), Box::new(self.expr(51)?)),
                None => Extra::In(Box::new(over)),
            };
        }
        let mut measure = None;
        if binder == Binder::AlmostAll && self.eat("∂").is_some() {
            measure = Some(Box::new(self.argument()?));
        }
        match binder {
            Binder::Fun => self.eat("=>").or_else(|| self.eat("↦"))?,
            _ => self.eat(",")?,
        }
        // How far the body runs, by the operator's own declaration.
        let body = self.expr(match binder {
            Binder::Sum | Binder::Prod | Binder::TSum | Binder::TProd => 67,
            Binder::Integral
            | Binder::LIntegral
            | Binder::Union
            | Binder::Inter
            | Binder::Sup
            | Binder::Inf
            | Binder::DirectSum => 60,
            _ => 0,
        })?;
        if matches!(binder, Binder::Integral | Binder::LIntegral) && self.eat("∂").is_some() {
            measure = Some(Box::new(self.expr(70)?));
        }
        Some(Expr::Bind {
            binder,
            groups,
            extra,
            body: Box::new(body),
            measure,
        })
    }

    /// After a binder's opening bracket: names and their type, to `close`.
    /// In `[…]` the names may be left out.
    fn bracketed(&mut self, bracket: Bracket, close: &str) -> Option<Group> {
        let from = self.at;
        let mut names = Vec::new();
        while let Some(Tok::Ident(w)) = self.peek() {
            if KEYWORDS.contains(&w.as_str()) {
                break;
            }
            names.push(match w.as_str() {
                "_" => Expr::Hole,
                w => Expr::Ident(w.to_string()),
            });
            self.at += 1;
        }
        if !names.is_empty() && self.eat(":").is_some() {
            let ty = self.expr(0)?;
            self.eat(close)?;
            return Some(Group {
                names,
                bracket,
                ty: Some(ty),
            });
        }
        if !names.is_empty() && bracket != Bracket::Inst && self.eat(close).is_some() {
            return Some(Group {
                names,
                bracket,
                ty: None,
            });
        }
        // `[Group G]`: a class with no name for its instance.
        if bracket == Bracket::Inst {
            self.at = from;
            let ty = self.expr(0)?;
            self.eat(close)?;
            return Some(Group {
                names: Vec::new(),
                bracket,
                ty: Some(ty),
            });
        }
        None
    }
}
