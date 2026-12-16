//! Lean's way of saying a thing turned into mathematics' way: `Set.Icc a b`
//! into `[a, b]`, `Nat.choose n k` into a binomial, a `Tendsto` into a
//! limit, `¬a = b` into `a ≠ b` — and the marks that are Lean's alone (a
//! coercion's arrow, a numeral's type) taken off.
//!
//! Each rule keeps the term's meaning: where a name could be more than
//! one thing (`n.sqrt` is the natural numbers' rounded root as well as
//! the reals'; `f.comp g` is `f` after `g` for maps and `f` before `g`
//! for functors), it is left as Lean wrote it.

use std::collections::HashSet;

use super::parse::{Binder, Bracket, Expr, Extra, Fence, Group, Known, Prefix};

/// Every name `e` uses or binds: what a variable made up here must not be.
pub(super) fn names(e: &Expr, into: &mut HashSet<String>) {
    walk(e, &mut |e| {
        if let Expr::Ident(name) = e {
            into.insert(name.split('.').next().unwrap_or(name).to_string());
        }
    });
}

/// Every name `e` binds: the variables of its own.
pub(super) fn bound(e: &Expr, into: &mut HashSet<String>) {
    walk(e, &mut |e| {
        let groups = match e {
            Expr::SetOf { group, .. } => std::slice::from_ref(&**group),
            Expr::Bind { groups, .. } => groups.as_slice(),
            Expr::If { name, .. } => {
                into.extend(name.clone());
                return;
            }
            _ => return,
        };
        for name in groups.iter().flat_map(|g| &g.names) {
            names(name, into);
        }
    });
}

/// `f` on `e` and on every term in it.
fn walk(e: &Expr, f: &mut impl FnMut(&Expr)) {
    f(e);
    let group = |g: &Group, f: &mut dyn FnMut(&Expr)| {
        for n in &g.names {
            f(n);
        }
        if let Some(ty) = &g.ty {
            f(ty);
        }
    };
    let extra = |x: &Extra, f: &mut dyn FnMut(&Expr)| match x {
        Extra::None => {}
        Extra::Pred(_, e) | Extra::In(e) => f(e),
        Extra::Range(a, b) => {
            f(a);
            f(b);
        }
    };
    let mut each = |e: &Expr| walk(e, f);
    match e {
        Expr::Ident(_) | Expr::Num(_) | Expr::Str(_) | Expr::Dots | Expr::Hole | Expr::Cdot => {}
        Expr::App(head, args) => {
            each(head);
            args.iter().for_each(each);
        }
        Expr::Bin(_, a, b) | Expr::Iter(a, b) => {
            each(a);
            each(b);
        }
        Expr::Deco(_, arg, a, b) => {
            if let Some(arg) = arg {
                each(arg);
            }
            each(a);
            each(b);
        }
        Expr::Mod(a, b, _, n) => {
            each(a);
            each(b);
            each(n);
        }
        Expr::Pre(_, a)
        | Expr::Fact(a)
        | Expr::Sup(a, _)
        | Expr::Sub(a, _)
        | Expr::Proj(a, _)
        | Expr::Paren(a) => each(a),
        Expr::Ascribe(a, ty) => {
            each(a);
            each(ty);
        }
        Expr::Tuple(items)
        | Expr::Anon(items)
        | Expr::List(_, items)
        | Expr::Set(items)
        | Expr::Fence(_, items) => items.iter().for_each(each),
        Expr::Index(a, _, items) => {
            each(a);
            items.iter().for_each(each);
        }
        Expr::SetOf {
            group: g,
            extra: x,
            pred,
        } => {
            group(g, &mut each);
            extra(x, &mut each);
            each(pred);
        }
        Expr::Bind {
            groups,
            extra: x,
            body,
            measure,
            ..
        } => {
            for g in groups {
                group(g, &mut each);
            }
            extra(x, &mut each);
            each(body);
            if let Some(m) = measure {
                each(m);
            }
        }
        Expr::If {
            cond, then, els, ..
        } => {
            each(cond);
            each(then);
            each(els);
        }
        Expr::NhdsWithin(within, at) => {
            if let Ok(within) = within {
                each(within);
            }
            each(at);
        }
        Expr::Known(_) => {}
    }
}

/// What a name of a namespace of one letter is marked with
/// ([`super::pieces_where`]), before it: no name Lean writes holds it.
pub(super) const DEFINED: char = '\u{1}';

/// A name whose first part is a namespace's, not a variable's: `Nat.succ`,
/// `Finset.sum`. A variable is one letter, or starts small.
pub(super) fn namespaced(name: &str) -> bool {
    if name.starts_with(DEFINED) {
        return true;
    }
    let root = name.split('.').next().unwrap_or(name);
    let letters = root.chars().filter(|c| c.is_alphabetic()).count();
    root.starts_with(|c: char| c.is_ascii_uppercase()) && letters >= 2
}

/// `name` as what it is asked of and what is asked: `n.succ` is `n` and
/// `succ`. `None` for a namespace's own name (`Nat.succ`).
fn method(name: &str) -> Option<(&str, &str)> {
    if namespaced(name) {
        return None;
    }
    name.rsplit_once('.')
}

fn boxed(e: Expr) -> Box<Expr> {
    Box::new(e)
}

fn ident(name: &str) -> Expr {
    Expr::Ident(name.to_string())
}

fn one() -> Expr {
    Expr::Num("1".to_string())
}

/// `e` out of the brackets that hold nothing but it.
pub(super) fn bare(e: &Expr) -> &Expr {
    match e {
        Expr::Paren(inner) => bare(inner),
        e => e,
    }
}

/// The relation that says `rel` does not hold.
fn denied(rel: &str) -> Option<&'static str> {
    Some(match rel {
        "=" => "≠",
        "≠" => "=",
        "∈" => "∉",
        "∉" => "∈",
        "<" => "≮",
        "≤" => "≰",
        ">" => "≯",
        "≥" => "≱",
        "∣" => "∤",
        "⊆" => "⊈",
        _ => return None,
    })
}

/// Sugar's state: the names taken, for the ones it makes up.
pub(super) struct Sugar {
    pub taken: HashSet<String>,
}

impl Sugar {
    fn all(&self, items: Vec<Expr>) -> Vec<Expr> {
        items.into_iter().map(|e| self.term(e)).collect()
    }

    fn group(&self, g: Group) -> Group {
        Group {
            names: g.names,
            bracket: g.bracket,
            ty: g.ty.map(|ty| self.term(ty)),
        }
    }

    fn extra(&self, x: Extra) -> Extra {
        match x {
            Extra::None => Extra::None,
            Extra::Pred(rel, e) => Extra::Pred(rel, boxed(self.term(*e))),
            Extra::In(e) => Extra::In(boxed(self.term(*e))),
            Extra::Range(a, b) => Extra::Range(boxed(self.term(*a)), boxed(self.term(*b))),
        }
    }

    /// `e` with every rule applied, inside out.
    pub(super) fn term(&self, e: Expr) -> Expr {
        match e {
            Expr::Ident(name) => self.name(name),
            Expr::App(head, args) => {
                let args = self.all(args);
                match *head {
                    Expr::Ident(name) => self.applied(name, args),
                    // Asked of a term: `(n + 1).choose k`.
                    Expr::Proj(of, what) => {
                        let of = self.term(*of);
                        let mut args = args;
                        if let Some((e, used)) = self.asked_with(&of, &what, &args) {
                            return rest(e, args.split_off(used));
                        }
                        match self.asked(&of, &what) {
                            Some(e) => Expr::App(boxed(e), args),
                            None => Expr::App(boxed(Expr::Proj(boxed(of), what)), args),
                        }
                    }
                    head => Expr::App(boxed(self.term(head)), args),
                }
            }
            // `(x : α) → β x`, `(x : α) × β x`: the brackets bind, and
            // their type is the point.
            Expr::Bin(op @ ("→" | "×"), lhs, rhs) if matches!(*lhs, Expr::Ascribe(..)) => {
                let Expr::Ascribe(names, ty) = *lhs else {
                    unreachable!()
                };
                let typed = Known::Typed(names, boxed(self.term(*ty)));
                Expr::Bin(op, boxed(Expr::Known(typed)), boxed(self.term(*rhs)))
            }
            Expr::Bin("''", f, s) => Expr::Known(Known::Image {
                pre: false,
                f: boxed(self.term(*f)),
                s: boxed(self.term(*s)),
            }),
            Expr::Bin("⁻¹'", f, s) => Expr::Known(Known::Image {
                pre: true,
                f: boxed(self.term(*f)),
                s: boxed(self.term(*s)),
            }),
            Expr::Bin(op, a, b) => Expr::Bin(op, boxed(self.term(*a)), boxed(self.term(*b))),
            Expr::Deco(op, arg, a, b) => Expr::Deco(
                op,
                arg.map(|arg| boxed(self.term(*arg))),
                boxed(self.term(*a)),
                boxed(self.term(*b)),
            ),
            Expr::Mod(a, b, kind, n) => Expr::Mod(
                boxed(self.term(*a)),
                boxed(self.term(*b)),
                kind,
                boxed(self.term(*n)),
            ),
            // A coercion is the same value: its arrow is Lean's.
            Expr::Pre(Prefix::Coe, a) => self.term(*a),
            Expr::Pre(Prefix::Not, a) => self.not(self.term(*a)),
            Expr::Pre(op, a) => Expr::Pre(op, boxed(self.term(*a))),
            Expr::Fact(a) => Expr::Fact(boxed(self.term(*a))),
            Expr::Sup(a, marks) => Expr::Sup(boxed(self.term(*a)), marks),
            Expr::Sub(a, marks) => Expr::Sub(boxed(self.term(*a)), marks),
            Expr::Proj(a, field) => {
                let a = self.term(*a);
                match self.asked(&a, &field) {
                    Some(e) => e,
                    None => Expr::Proj(boxed(a), field),
                }
            }
            Expr::Paren(a) => Expr::Paren(boxed(self.term(*a))),
            // A term's type, said in passing, is Lean's: the term stays,
            // in the brackets it stood in.
            Expr::Ascribe(a, _) => Expr::Paren(boxed(self.term(*a))),
            Expr::Tuple(items) => Expr::Tuple(self.all(items)),
            Expr::Anon(items) => Expr::Anon(self.all(items)),
            Expr::List(open, items) => Expr::List(open, self.all(items)),
            Expr::Set(items) => Expr::Set(self.all(items)),
            Expr::Fence(fence, items) => Expr::Fence(fence, self.all(items)),
            Expr::Index(a, open, items) => Expr::Index(boxed(self.term(*a)), open, self.all(items)),
            Expr::SetOf { group, extra, pred } => Expr::SetOf {
                group: Box::new(self.group(*group)),
                extra: self.extra(extra),
                pred: boxed(self.term(*pred)),
            },
            Expr::Bind {
                binder,
                groups,
                extra,
                body,
                measure,
            } => Expr::Bind {
                binder,
                groups: groups.into_iter().map(|g| self.group(g)).collect(),
                extra: self.extra(extra),
                body: boxed(self.term(*body)),
                measure: measure.map(|m| boxed(self.term(*m))),
            },
            Expr::If {
                name,
                cond,
                then,
                els,
            } => Expr::If {
                name,
                cond: boxed(self.term(*cond)),
                then: boxed(self.term(*then)),
                els: boxed(self.term(*els)),
            },
            Expr::Iter(f, n) => Expr::Iter(boxed(self.term(*f)), boxed(self.term(*n))),
            Expr::NhdsWithin(within, at) => {
                Expr::NhdsWithin(within.map(|w| boxed(self.term(*w))), boxed(self.term(*at)))
            }
            e @ (Expr::Num(_)
            | Expr::Str(_)
            | Expr::Dots
            | Expr::Hole
            | Expr::Cdot
            | Expr::Known(_)) => e,
        }
    }

    /// `¬a`: a relation denied is the relation's own denial; what binds
    /// looser than `¬` reads on is bracketed, as it is meant.
    fn not(&self, a: Expr) -> Expr {
        match bare(&a) {
            Expr::Bin(rel, lhs, rhs) if denied(rel).is_some() => {
                Expr::Bin(denied(rel).unwrap_or(rel), lhs.clone(), rhs.clone())
            }
            Expr::Bind {
                binder: Binder::Exists,
                groups,
                extra,
                body,
                measure,
            } => Expr::Bind {
                binder: Binder::NotExists,
                groups: groups.clone(),
                extra: extra.clone(),
                body: body.clone(),
                measure: measure.clone(),
            },
            Expr::Bin(..) | Expr::Deco(..) | Expr::Mod(..) if !matches!(a, Expr::Paren(_)) => {
                Expr::Pre(Prefix::Not, boxed(Expr::Paren(boxed(a))))
            }
            _ => Expr::Pre(Prefix::Not, boxed(a)),
        }
    }

    /// A name alone: one asked of a variable (`n.succ`), or a constant
    /// mathematics writes its own way.
    fn name(&self, name: String) -> Expr {
        if let Some((of, what)) = method(&name) {
            // What it is asked of may be asked something itself:
            // `a.natAbs.succ`.
            let asked_of = self.name(of.to_string());
            if let Some(e) = self.asked(&asked_of, what) {
                return e;
            }
            if !matches!(asked_of, Expr::Ident(_)) {
                return Expr::Proj(boxed(asked_of), what.to_string());
            }
        }
        match name.as_str() {
            "Real.pi" => ident("π"),
            "nhds" => ident("𝓝"),
            _ => Expr::Ident(name),
        }
    }

    /// `of.what` with no arguments.
    fn asked(&self, of: &Expr, what: &str) -> Option<Expr> {
        let of = boxed(of.clone());
        Some(match what {
            "succ" => Expr::Bin("+", of, boxed(one())),
            "pred" => Expr::Bin("-", of, boxed(one())),
            "factorial" => Expr::Fact(of),
            "card" | "natAbs" | "ncard" | "encard" => Expr::Fence(Fence::Abs, vec![*of]),
            "re" => Expr::Known(Known::Func("\\operatorname{Re}", of)),
            "im" => Expr::Known(Known::Func("\\operatorname{Im}", of)),
            _ => return None,
        })
    }

    /// A name applied: mathematics' own notation where there is one for
    /// as many arguments as the rule takes, the rest applied to that.
    fn applied(&self, name: String, mut args: Vec<Expr>) -> Expr {
        let bare_name = name.strip_prefix('@').unwrap_or(&name);
        // Asked of a variable: `n.choose k`, `s.sum fun i => …`.
        if let Some((of, what)) = method(bare_name) {
            let proof = proof_name(of);
            let of = self.name(of.to_string());
            if !(proof && what == "choose")
                && let Some((e, used)) = self.asked_with(&of, what, &args)
            {
                return rest(e, args.split_off(used));
            }
            if let Some(e) = self.asked(&of, what) {
                return Expr::App(boxed(e), args);
            }
        }
        match self.known(bare_name, &args) {
            Some((e, used)) => rest(e, args.split_off(used)),
            None => Expr::App(boxed(self.name(name)), args),
        }
    }

    /// `of.what args…`: the rule's notation, and how many arguments it
    /// took.
    fn asked_with(&self, of: &Expr, what: &str, args: &[Expr]) -> Option<(Expr, usize)> {
        let of = || boxed(of.clone());
        let first = || boxed(args[0].clone());
        if args.is_empty() {
            return None;
        }
        Some((
            match what {
                "choose" => Expr::Known(Known::Binom(of(), first())),
                "gcd" => Expr::Known(Known::Call("\\gcd", vec![*of(), args[0].clone()])),
                "lcm" => Expr::Known(Known::Call(
                    "\\operatorname{lcm}",
                    vec![*of(), args[0].clone()],
                )),
                "sum" => self.over(Binder::Sum, Some(*of()), &args[0])?,
                "prod" => self.over(Binder::Prod, Some(*of()), &args[0])?,
                _ => return None,
            },
            1,
        ))
    }

    /// `∑ x ∈ s, body` from the function `Finset.sum s` is given, when it
    /// is one written out with a single name.
    fn over(&self, binder: Binder, s: Option<Expr>, f: &Expr) -> Option<Expr> {
        let Expr::Bind {
            binder: Binder::Fun,
            groups,
            extra: Extra::None,
            body,
            ..
        } = bare(f)
        else {
            return None;
        };
        let [group] = groups.as_slice() else {
            return None;
        };
        if group.names.len() != 1 {
            return None;
        }
        let whole = matches!(&s, Some(Expr::Ident(n)) if n == "Finset.univ" || n == "univ");
        Some(Expr::Bind {
            binder,
            groups: vec![Group {
                names: group.names.clone(),
                bracket: Bracket::None,
                ty: None,
            }],
            extra: match s {
                Some(s) if !whole => Extra::Pred("∈", boxed(s)),
                _ => Extra::None,
            },
            body: body.clone(),
            measure: None,
        })
    }

    /// A constant applied: the notation, and how many arguments it took.
    fn known(&self, name: &str, args: &[Expr]) -> Option<(Expr, usize)> {
        let arg = |i: usize| args.get(i).cloned().map(boxed);
        let func = |tex: &'static str| Some((Expr::Known(Known::Func(tex, arg(0)?)), 1));
        let call =
            |tex: &'static str| Some((Expr::Known(Known::Call(tex, vec![*arg(0)?, *arg(1)?])), 2));
        let fenced = |fence: Fence| Some((Expr::Fence(fence, vec![*arg(0)?]), 1));
        // `Set.Icc a b` and its seven kin, in `Set`, in `Finset`, or
        // opened.
        let interval = name
            .strip_prefix("Set.")
            .or_else(|| name.strip_prefix("Finset."))
            .unwrap_or(name);
        if let Some((left, right)) = match interval {
            "Icc" => Some((Some(false), Some(false))),
            "Ico" => Some((Some(false), Some(true))),
            "Ioc" => Some((Some(true), Some(false))),
            "Ioo" => Some((Some(true), Some(true))),
            "Ici" => Some((Some(false), None)),
            "Ioi" => Some((Some(true), None)),
            "Iic" => Some((None, Some(false))),
            "Iio" => Some((None, Some(true))),
            _ => None,
        } {
            let used = usize::from(left.is_some()) + usize::from(right.is_some());
            let from = left.and(arg(0));
            let to = right.and(arg(used - 1));
            if from.is_some() != left.is_some() || to.is_some() != right.is_some() {
                return None;
            }
            return Some((
                Expr::Known(Known::Interval {
                    open_left: left.unwrap_or(true),
                    open_right: right.unwrap_or(true),
                    from,
                    to,
                }),
                used,
            ));
        }
        match name {
            "Real.sin" | "Complex.sin" | "sin" => func("\\sin"),
            "Real.cos" | "Complex.cos" | "cos" => func("\\cos"),
            "Real.tan" | "Complex.tan" | "tan" => func("\\tan"),
            "Real.sinh" | "Complex.sinh" | "sinh" => func("\\sinh"),
            "Real.cosh" | "Complex.cosh" | "cosh" => func("\\cosh"),
            "Real.tanh" | "Complex.tanh" | "tanh" => func("\\tanh"),
            "Real.arcsin" | "arcsin" => func("\\arcsin"),
            "Real.arccos" | "arccos" => func("\\arccos"),
            "Real.arctan" | "arctan" => func("\\arctan"),
            "Real.log" | "Complex.log" => func("\\log"),
            "Complex.re" => func("\\operatorname{Re}"),
            "Complex.im" => func("\\operatorname{Im}"),
            "sSup" => func("\\sup"),
            "sInf" => func("\\inf"),
            "Real.exp" | "Complex.exp" | "NNReal.exp" | "rexp" | "cexp" => {
                Some((Expr::Known(Known::Exp(arg(0)?)), 1))
            }
            "Real.sqrt" | "NNReal.sqrt" => Some((Expr::Pre(Prefix::Sqrt, arg(0)?), 1)),
            "abs" | "Complex.abs" | "Int.natAbs" | "Finset.card" | "Fintype.card" | "Nat.card"
            | "Multiset.card" | "Set.ncard" | "Set.encard" => fenced(Fence::Abs),
            "norm" => fenced(Fence::Norm),
            "Int.floor" | "Nat.floor" => fenced(Fence::Floor),
            "Int.ceil" | "Nat.ceil" => fenced(Fence::Ceil),
            "Nat.factorial" => Some((Expr::Fact(arg(0)?), 1)),
            "Nat.succ" => Some((Expr::Bin("+", arg(0)?, boxed(one())), 1)),
            "Nat.pred" => Some((Expr::Bin("-", arg(0)?, boxed(one())), 1)),
            // The same value in a wider type.
            "Nat.cast" | "Int.cast" | "Rat.cast" | "NNRat.cast" | "Complex.ofReal"
            | "Int.ofNat" => Some((Expr::Paren(arg(0)?), 1)),
            "Nat.choose" => Some((Expr::Known(Known::Binom(arg(0)?, arg(1)?)), 2)),
            "Nat.gcd" | "Int.gcd" | "gcd" => call("\\gcd"),
            "Nat.lcm" | "Int.lcm" | "lcm" => call("\\operatorname{lcm}"),
            "max" | "Max.max" => call("\\max"),
            "min" | "Min.min" => call("\\min"),
            "dist" => call("\\operatorname{dist}"),
            "Real.logb" => Some((Expr::Known(Known::LogBase(arg(0)?, arg(1)?)), 2)),
            "Real.rpow" | "HPow.hPow" | "Pow.pow" => Some((Expr::Bin("^", arg(0)?, arg(1)?), 2)),
            "Function.comp" => Some((Expr::Bin("∘", arg(0)?, arg(1)?), 2)),
            "Set.image" => Some((
                Expr::Known(Known::Image {
                    pre: false,
                    f: arg(0)?,
                    s: arg(1)?,
                }),
                2,
            )),
            "Set.preimage" => Some((
                Expr::Known(Known::Image {
                    pre: true,
                    f: arg(0)?,
                    s: arg(1)?,
                }),
                2,
            )),
            "Finset.sum" => Some((
                self.over(Binder::Sum, args.first().cloned(), args.get(1)?)?,
                2,
            )),
            "Finset.prod" => Some((
                self.over(Binder::Prod, args.first().cloned(), args.get(1)?)?,
                2,
            )),
            // The derivative of a function with a name: `f'`.
            "deriv" => {
                let f = arg(0)?;
                let plain = matches!(&*f, Expr::Ident(n) if n.chars().count() == 1);
                match (plain, arg(1)) {
                    (false, _) => None,
                    (true, Some(x)) => Some((Expr::Known(Known::Deriv(f, Some(x))), 2)),
                    (true, None) => Some((Expr::Known(Known::Deriv(f, None)), 1)),
                }
            }
            "Filter.Tendsto" | "Tendsto" => Some((self.limit(args)?, 3)),
            // A type with what stands in for it when it is left out:
            // the type.
            "autoParam" | "optParam" if args.len() == 2 => Some((*arg(0)?, 2)),
            _ => None,
        }
    }

    /// `Tendsto f l₁ l₂` as a limit, when both filters are ones a limit
    /// is written for: a point's neighbourhoods (all, or to one side),
    /// and the two infinities.
    fn limit(&self, args: &[Expr]) -> Option<Expr> {
        let [f, source, target, ..] = args else {
            return None;
        };
        let infinity = |e: &Expr| match bare(e) {
            Expr::Ident(n) if n == "atTop" || n == "Filter.atTop" => Some(ident("∞")),
            Expr::Ident(n) if n == "atBot" || n == "Filter.atBot" => {
                Some(Expr::Pre(Prefix::Neg, boxed(ident("∞"))))
            }
            _ => None,
        };
        let at = |e: &Expr| match bare(e) {
            Expr::App(head, point) if point.len() == 1 => match &**head {
                Expr::Ident(n) if n == "𝓝" || n == "nhds" => Some(point[0].clone()),
                _ => None,
            },
            _ => None,
        };
        let (to, side, sequence) = match bare(source) {
            Expr::NhdsWithin(Err(">"), a) => ((**a).clone(), Some("+"), false),
            Expr::NhdsWithin(Err("<"), a) => ((**a).clone(), Some("-"), false),
            e => match (at(e), infinity(e)) {
                (Some(a), _) => (a, None, false),
                (None, Some(inf)) => (inf, None, true),
                (None, None) => return None,
            },
        };
        let value = at(target).or_else(|| infinity(target))?;
        // The function written out names its own variable; a function by
        // name is given one that nothing in the term is called.
        let (var, body) = match bare(f) {
            Expr::Bind {
                binder: Binder::Fun,
                groups,
                extra: Extra::None,
                body,
                ..
            } => match groups.as_slice() {
                [group] if group.names.len() == 1 && matches!(group.names[0], Expr::Ident(_)) => {
                    (group.names[0].clone(), (**body).clone())
                }
                _ => return None,
            },
            f @ (Expr::Ident(_) | Expr::App(..) | Expr::Bin("∘", ..)) => {
                let pool: &[&str] = match sequence {
                    true => &["n", "k", "m", "j"],
                    false => &["x", "y", "t", "s"],
                };
                let var = pool.iter().find(|v| !self.taken.contains(**v))?;
                let head = match f {
                    Expr::Ident(_) => f.clone(),
                    f => Expr::Paren(boxed(f.clone())),
                };
                (ident(var), Expr::App(boxed(head), vec![ident(var)]))
            }
            _ => return None,
        };
        let lim = Known::Lim {
            var: boxed(var),
            to: boxed(to),
            side,
            body: boxed(body),
        };
        Some(Expr::Bin("=", boxed(Expr::Known(lim)), boxed(value)))
    }
}

/// Whether `name` is one a proof is given (`h`, `hx`, `h₁`, `this`): of
/// a proof that something exists, `choose` is the thing, not a binomial.
fn proof_name(name: &str) -> bool {
    let root = name.split('.').next().unwrap_or(name);
    root == "this" || root.starts_with(['h', 'H'])
}

/// `e` applied to what its rule left over.
fn rest(e: Expr, left: Vec<Expr>) -> Expr {
    match left.is_empty() {
        true => e,
        false => Expr::App(boxed(Expr::Paren(boxed(e))), left),
    }
}
