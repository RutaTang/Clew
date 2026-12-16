use super::*;

/// `lean` as TeX, its pieces joined where a line may break.
#[track_caller]
fn tex(lean: &str) -> String {
    term(lean)
        .unwrap_or_else(|| panic!("not read: {lean}"))
        .join(" | ")
}

#[track_caller]
fn all(cases: &[(&str, &str)]) {
    for (lean, expected) in cases {
        assert_eq!(tex(lean), *expected, "{lean}");
    }
}

#[test]
fn sums_and_products_carry_their_limits() {
    all(&[
        (
            r#"∑ i ∈ Finset.range (n + 1), (i : ℚ) = n * (n + 1) / 2"#,
            r#"\sum_{i = 0}^{n} i = \frac{n \cdot (n + 1)}{2}"#,
        ),
        (
            r#"∑ i ∈ Finset.range n, f i ≤ ∑ i ∈ Finset.range n, g i"#,
            r#"\sum_{i < n} f(i){} | {}\le \sum_{i < n} g(i)"#,
        ),
        (
            r#"∏ i ∈ Finset.Icc 1 n, i = n !"#,
            r#"\prod_{i = 1}^{n} i = n!"#,
        ),
        (
            r#"∑ x ∈ s, ∑ y ∈ t, f x y = ∑ y ∈ t, ∑ x ∈ s, f x y"#,
            r#"\sum_{x \in s} \sum_{y \in t} f(x, y){} | {}= \sum_{y \in t} \sum_{x \in s} f(x, y)"#,
        ),
    ]);
}

#[test]
fn limits_are_written_as_limits() {
    all(&[
        (
            r#"Filter.Tendsto (fun n => 1 / (n : ℝ)) Filter.atTop (nhds 0)"#,
            r#"\lim_{n \to \infty} \frac{1}{n} = 0"#,
        ),
        (
            r#"Tendsto f atTop (𝓝 a)"#,
            r#"\lim_{n \to \infty} f(n) = a"#,
        ),
        (
            r#"Tendsto (fun x => x ^ 2) (𝓝 2) (𝓝 4)"#,
            r#"\lim_{x \to 2} x^{2} = 4"#,
        ),
        (
            r#"Tendsto f (𝓝[>] 0) atTop"#,
            r#"\lim_{x \to 0^{+}} f(x) = \infty"#,
        ),
    ]);
}

#[test]
fn integrals_name_their_variable() {
    all(&[
        (
            r#"∫ x in a..b, f x = F b - F a"#,
            r#"\int_{a}^{b} f(x)\,\mathrm{d}x{} | {}= F(b) - F(a)"#,
        ),
        (
            r#"∫ x in (0)..π, Real.sin x = 2"#,
            r#"\int_{0}^{\pi} \sin x\,\mathrm{d}x = 2"#,
        ),
        (
            r#"∫ x, f x ∂μ ≤ ∫ x, g x ∂μ"#,
            r#"\int f(x)\,\mathrm{d}\mu(x){} | {}\le \int g(x)\,\mathrm{d}\mu(x)"#,
        ),
    ]);
}

#[test]
fn quantifiers_keep_what_they_range_over() {
    all(&[
        (
            r#"∀ ε > 0, ∃ N, ∀ n ≥ N, |a n - L| < ε"#,
            r#"\forall \varepsilon > 0,\;{} | {}\exists N,\;{} | {}\forall n \ge N,\;{} | {}\lvert a(n) - L \rvert < \varepsilon"#,
        ),
        (
            r#"∀ (x y : ℝ), x ≤ y → f x ≤ f y"#,
            r#"\forall x\ y : \mathbb{R},\;{} | {}x \le y \to f(x) \le f(y)"#,
        ),
        (
            r#"∀ x ∈ s, ∀ y ∈ s, x ≠ y → f x ≠ f y"#,
            r#"\forall x \in s,\;{} | {}\forall y \in s,\;{} | {}x \ne y \to f(x) \ne f(y)"#,
        ),
        (r#"∃! x, f x = 0"#, r#"\exists! x,\;f(x) = 0"#),
        (r#"¬∃ x, p x"#, r#"\nexists x,\;p(x)"#),
        (
            r#"∀ {α : Type u_1} [inst : Group α] (a b : α), a * b = b * a"#,
            r#"\forall \{\alpha : \mathrm{Type}\ u_{1}\}\ [\mathit{inst} : \mathrm{Group}\ \alpha]\ (a\ b : \alpha),\;{} | {}a \cdot b = b \cdot a"#,
        ),
    ]);
}

#[test]
fn arithmetic_is_set_as_it_is_written_by_hand() {
    all(&[
        (r#"2 * x + 3 * y = 5"#, r#"2x + 3y = 5"#),
        (r#"2 * 3 = 6"#, r#"2 \cdot 3 = 6"#),
        (
            r#"(a + b) ^ 2 = a ^ 2 + 2 * a * b + b ^ 2"#,
            r#"(a + b)^{2}{} | {}= a^{2} + 2a \cdot b + b^{2}"#,
        ),
        (
            r#"a / b / c = a / (b * c)"#,
            r#"\frac{\frac{a}{b}}{c} = \frac{a}{b \cdot c}"#,
        ),
        (r#"1 / (x + 1) < 1 / x"#, r#"\frac{1}{x + 1} < \frac{1}{x}"#),
        (r#"x ^ (1 / 2) = √x"#, r#"x^{1 / 2} = \sqrt{x}"#),
        (
            r#"(a ^ m) ^ n = a ^ (m * n)"#,
            r#"(a^{m})^{n} = a^{m \cdot n}"#,
        ),
        (
            r#"(a * b)⁻¹ = b⁻¹ * a⁻¹"#,
            r#"(a \cdot b)^{-1} = b^{-1} \cdot a^{-1}"#,
        ),
        (r#"-1 ^ n = -1"#, r#"-1^{n} = -1"#),
        (r#"(-1) ^ n = 1"#, r#"(-1)^{n} = 1"#),
        (r#"a - (b - c) = a - b + c"#, r#"a - (b - c) = a - b + c"#),
        (
            r#"(a + b) % n = (a % n + b % n) % n"#,
            r#"(a + b) \bmod n{} | {}= (a \bmod n + b \bmod n) \bmod n"#,
        ),
        (
            r#"(1 / 2 : ℝ) ^ n → 0"#,
            r#"\left(\frac{1}{2}\right)^{n} \to 0"#,
        ),
    ]);
}

#[test]
fn named_functions_take_their_own_notation() {
    all(&[
        (
            r#"Real.sqrt (x ^ 2 + y ^ 2) ≤ |x| + |y|"#,
            r#"\sqrt{x^{2} + y^{2}} \le \lvert x \rvert + \lvert y \rvert"#,
        ),
        (
            r#"Real.exp (x + y) = Real.exp x * Real.exp y"#,
            r#"\mathrm{e}^{x + y} = \mathrm{e}^{x} \cdot \mathrm{e}^{y}"#,
        ),
        (
            r#"rexp (-x ^ 2 / 2) ≤ 1"#,
            r#"\exp\left(\frac{-x^{2}}{2}\right) \le 1"#,
        ),
        (
            r#"Real.log (x * y) = Real.log x + Real.log y"#,
            r#"\log(x \cdot y) = \log x + \log y"#,
        ),
        (
            r#"Real.sin x ^ 2 + Real.cos x ^ 2 = 1"#,
            r#"(\sin x)^{2} + (\cos x)^{2} = 1"#,
        ),
        (
            r#"Real.cos (π / 3) = 1 / 2"#,
            r#"\cos\left(\frac{\pi}{3}\right) = \frac{1}{2}"#,
        ),
        (
            r#"n.choose k = n ! / (k ! * (n - k)!)"#,
            r#"\binom{n}{k} = \frac{n!}{k! \cdot (n - k)!}"#,
        ),
        (
            r#"(n + 1).choose (k + 1) = n.choose k + n.choose (k + 1)"#,
            r#"\binom{n + 1}{k + 1} = \binom{n}{k} + \binom{n}{k + 1}"#,
        ),
        (
            r#"a.gcd b = b.gcd (a % b)"#,
            r#"\gcd(a, b) = \gcd(b, a \bmod b)"#,
        ),
        (
            r#"(a + b) / 2 ≤ max a b"#,
            r#"\frac{a + b}{2} \le \max(a, b)"#,
        ),
        (r#"deriv f x = 2 * x"#, r#"f'(x) = 2x"#),
        (
            r#"dist x z ≤ dist x y + dist y z"#,
            r#"\operatorname{dist}(x, z){} | {}\le \operatorname{dist}(x, y){} | {}+ \operatorname{dist}(y, z)"#,
        ),
        (
            r#"z.re ^ 2 + z.im ^ 2 = Complex.abs z ^ 2"#,
            r#"(\operatorname{Re} z)^{2} + (\operatorname{Im} z)^{2} = \lvert z \rvert^{2}"#,
        ),
        (
            r#"Complex.exp (↑π * Complex.I) = -1"#,
            r#"\mathrm{e}^{\pi \cdot \mathrm{i}} = -1"#,
        ),
        (r#"n.succ ≤ m"#, r#"n + 1 \le m"#),
    ]);
}

#[test]
fn sets_and_intervals() {
    all(&[
        (r#"x ∈ Set.Icc 0 1"#, r#"x \in [0, 1]"#),
        (r#"Set.Ioo a b ⊆ Set.Icc a b"#, r#"(a, b) \subseteq [a, b]"#),
        (
            r#"f '' (s ∪ t) = f '' s ∪ f '' t"#,
            r#"f[s \cup t] = f[s] \cup f[t]"#,
        ),
        (
            r#"f ⁻¹' (u ∩ v) = f ⁻¹' u ∩ f ⁻¹' v"#,
            r#"f^{-1}[u \cap v]{} | {}= f^{-1}[u] \cap f^{-1}[v]"#,
        ),
        (
            r#"{x | 0 < x ∧ x < 1} ⊆ Set.Ioo 0 1"#,
            r#"\{ x \mid 0 < x \land x < 1 \}{} | {}\subseteq (0, 1)"#,
        ),
        (
            r#"x ∈ ⋂ i, A i ↔ ∀ i, x ∈ A i"#,
            r#"x \in \bigcap_{i} A(i){} | {}\leftrightarrow \forall i,\;{} | {}x \in A(i)"#,
        ),
        (
            r#"(s ∪ t).card ≤ s.card + t.card"#,
            r#"\lvert s \cup t \rvert \le \lvert s \rvert + \lvert t \rvert"#,
        ),
        (
            r#"s ⊆ t → sᶜ ⊇ tᶜ"#,
            r#"s \subseteq t \to s^{\mathsf{c}} \supseteq t^{\mathsf{c}}"#,
        ),
        (
            r#"⨆ i, f i ≤ a ↔ ∀ i, f i ≤ a"#,
            r#"\sup_{i} f(i) \le a{} | {}\leftrightarrow \forall i,\;{} | {}f(i) \le a"#,
        ),
    ]);
}

#[test]
fn a_denial_is_the_denied_relation() {
    all(&[
        (r#"¬a ∣ b"#, r#"a \nmid b"#),
        (r#"¬x ∈ s"#, r#"x \notin s"#),
        (r#"¬(a < b ∧ b < c)"#, r#"\neg (a < b \land b < c)"#),
    ]);
}

#[test]
fn casts_and_ascriptions_are_not_shown() {
    all(&[
        (r#"(↑n : ℝ) ≤ ↑m"#, r#"n \le m"#),
        (r#"↑(a + b) = (↑a : ℝ) + ↑b"#, r#"a + b = a + b"#),
        (r#"x ∈ (⊤ : Submodule R M)"#, r#"x \in \top"#),
    ]);
}

#[test]
fn fences() {
    all(&[
        (
            r#"‖c • x‖ = |c| * ‖x‖"#,
            r#"\lVert c \bullet x \rVert = \lvert c \rvert \cdot \lVert x \rVert"#,
        ),
        (r#"x < ⌊x⌋₊ + 1"#, r#"x < \lfloor x \rfloor_{+} + 1"#),
        (
            r#"||a| - |b|| ≤ |a - b|"#,
            r#"\lvert \lvert a \rvert - \lvert b \rvert \rvert \le \lvert a - b \rvert"#,
        ),
        (
            r#"⟪x, y⟫_ℝ = 0"#,
            r#"\langle x, y \rangle_{\mathbb{R}} = 0"#,
        ),
    ]);
}

#[test]
fn applications() {
    all(&[
        (r#"StrictMono f"#, r#"\mathrm{StrictMono}\ f"#),
        (r#"(f ∘ g) x = f (g x)"#, r#"(f \circ g)(x) = f(g(x))"#),
        (
            r#"HasDerivAt f (f' x) x"#,
            r#"\mathrm{HasDerivAt}\ f\ f'(x)\ x"#,
        ),
        (
            r#"Continuous fun x => f x + g x"#,
            r#"\mathrm{Continuous}\ (x \mapsto f(x){} | {}+ g(x))"#,
        ),
        (
            r#"μ (s ∪ t) ≤ μ s + μ t"#,
            r#"\mu(s \cup t) \le \mu(s) + \mu(t)"#,
        ),
        (
            r#"xs.length + ys.length = (xs ++ ys).length"#,
            r#"\mathit{xs}.\mathrm{length} + \mathit{ys}.\mathrm{length}{} | {}= (\mathit{xs} \mathbin{+\!\!+} \mathit{ys}).\mathrm{length}"#,
        ),
        (
            r#"(Nat.factorization n) p = 0"#,
            r#"(\mathrm{Nat}.\mathrm{factorization}\ n)(p){} | {}= 0"#,
        ),
        (r#"f^[n] x = x"#, r#"f^{[n]}(x) = x"#),
        (
            r#"φ.comp ψ = F.comp G"#,
            r#"\varphi.\mathrm{comp}(\psi) = F.\mathrm{comp}(G)"#,
        ),
        (
            r#"h.choose n ≤ n.choose 2"#,
            r#"h.\mathrm{choose}(n) \le \binom{n}{2}"#,
        ),
    ]);
}

#[test]
fn conditions_are_cases() {
    all(&[(
        r#"if x < 0 then -x else x"#,
        r#"\begin{cases} -x & \text{if } x < 0 \\ x & \text{else} \end{cases}"#,
    )]);
}

#[test]
fn decorated_operators() {
    all(&[
        (r#"a ≡ b [ZMOD n]"#, r#"a \equiv b \pmod{n}"#),
        (r#"f =ᶠ[l] g"#, r#"f \mathrel{=^{\mathrm{f}}_{l}} g"#),
        (r#"M →ₗ[R] N"#, r#"M \mathrel{\to_{\mathrm{l}[R]}} N"#),
        (r#"R →+* S"#, r#"R \mathrel{\to_{+*}} S"#),
        (r#"E →L[𝕜] F"#, r#"E \mathrel{\to_{\mathrm{L}[\Bbbk]}} F"#),
        (
            r#"(fun x => f x * g x) =O[l] h"#,
            r#"(x \mapsto f(x) \cdot g(x)) \mathrel{= O_{l}} h"#,
        ),
        (
            r#"Pairwise (r on f)"#,
            r#"\mathrm{Pairwise}\ (r \mathbin{\mathrm{on}} f)"#,
        ),
    ]);
}

#[test]
fn names_and_types() {
    all(&[
        (r#"x✝ + 0 = x✝"#, r#"x^{\dagger} + 0 = x^{\dagger}"#),
        (r#"ℚ_[p]"#, r#"\mathbb{Q}_{p}"#),
        (r#"Type u_1"#, r#"\mathrm{Type}\ u_{1}"#),
        (r#"ℝ≥0∞"#, r#"\overline{\mathbb{R}}_{\ge 0}"#),
        (
            r#"(x : ℝ≥0) → ℝ"#,
            r#"(x : \mathbb{R}_{\ge 0}) \to \mathbb{R}"#,
        ),
        (
            r#"ℕ → ℕ → Prop"#,
            r#"\mathbb{N} \to \mathbb{N} \to \mathrm{Prop}"#,
        ),
        (r#"Real.pi > 3"#, r#"\pi > 3"#),
    ]);
}

#[test]
fn brackets_that_say_nothing_in_mathematics_are_dropped() {
    all(&[
        // Lean brackets a sum for its body not to run on through `=`.
        ("(∑ i ∈ s, f i) = n", "\\sum_{i \\in s} f(i) = n"),
        ("x = (∑ i ∈ s, f i)", "x = \\sum_{i \\in s} f(i)"),
        ("a ∈ (s ∪ t)", "a \\in s \\cup t"),
        // A relation beside a connective.
        ("(a + b) = c ∧ (c < d)", "a + b = c \\land c < d"),
        ("(¬p) ∧ q", "\\neg p \\land q"),
        ("(p x) ↔ (q x)", "p(x) \\leftrightarrow q(x)"),
        // What mathematics reads otherwise than Lean keeps its own.
        ("(a = b) = c", "(a = b) = c"),
        ("(a = b) × (c = d)", "(a = b) \\times (c = d)"),
        ("(a ∧ b) ∨ c", "(a \\land b) \\lor c"),
        ("(∀ x, p x) ∧ q", "(\\forall x,\\;p(x)) \\land q"),
        ("(fun x ↦ x) = id", "(x \\mapsto x) = \\mathrm{id}"),
        ("(f =O[l] g) = h", "(f \\mathrel{= O_{l}} g) = h"),
        ("(a - b) - c", "(a - b) - c"),
    ]);
}

#[test]
fn notation_found_in_mathlibs_statements() {
    all(&[
        // `f <| x` is `f (x)`.
        ("Fact <| 0 < n", "\\mathrm{Fact}\\ (0 < n)"),
        ("f <| g <| x + 1", "f(g(x + 1))"),
        ("f a <| b", "f(a, b)"),
        // The coercion itself, and a name whose namespace is not written.
        ("s.map (↑)", "s.\\mathrm{map}(\\uparrow)"),
        ("E ≤ .comap φ F", "E \\le \\mathit{comap}\\ \\varphi\\ F"),
        // A name's type before what it ranges over.
        ("∫ x : ℝ in a..u, f x", "\\int_{a}^{u} f(x)\\,\\mathrm{d}x"),
        // Matrices.
        (
            "!![1, 2; 3, 4]",
            "\\begin{pmatrix} 1 & 2 \\\\ 3 & 4 \\end{pmatrix}",
        ),
        // Decorated operators: the longest that fits, each at the
        // precedence Mathlib declares.
        ("ι →ᵇᵃ[I] F", "\\iota \\mathrel{\\to^{\\mathrm{ba}}_{I}} F"),
        ("a ~ᵤ b", "a \\mathrel{\\sim_{\\mathrm{u}}} b"),
        ("A *ᵥ v", "A \\mathbin{*_{\\mathrm{v}}} v"),
        ("a ::ₘ m", "a \\mathbin{::_{\\mathrm{m}}} m"),
        ("f x ⤳ f y", "f(x) \\rightsquigarrow f(y)"),
        ("V ⊨ T", "V \\models T"),
        ("∠ a b c = π", "\\angle(a, b, c) = \\pi"),
        // A quotient's brackets grow with what they hold.
        (
            "⟦a / b⟧",
            "\\left[\\!\\!\\left[ \\frac{a}{b} \\right]\\!\\!\\right]",
        ),
    ]);
}

#[test]
fn what_is_not_a_term_is_not_read() {
    for lean in [
        "",
        "by simp",
        "match n with | 0 => 1 | _ => 2",
        "{ val := 1, property := h }",
        "h ▸ x = y",
        "f <$> x",
        "fun₀ | i => r",
        "x + ",
        "(x + y",
        "let y := x; y + 1",
    ] {
        assert_eq!(term(lean), None, "{lean}");
    }
}

#[test]
fn every_piece_is_ascii_and_stands_alone() {
    let wide = "∀ ε > 0, ∃ δ > 0, ∀ (x : ℝ), |x - a| < δ → |f x - f a| < ε";
    let pieces = term(wide).expect("read");
    assert!(pieces.len() > 1, "a wide formula is cut: {pieces:?}");
    for piece in &pieces {
        assert!(piece.is_ascii(), "{piece}");
        // Brackets and groups close inside the piece they open in.
        let depth = piece.chars().fold(0i32, |d, c| match c {
            '{' => d + 1,
            '}' => d - 1,
            _ => d,
        });
        assert_eq!(depth, 0, "{piece}");
    }
    // A short one is one piece.
    assert_eq!(term("a + b = b + a").map(|p| p.len()), Some(1));
}

#[test]
fn a_binomial_is_not_made_of_a_proof() {
    // `h.choose` is what a proof of existence gives.
    assert!(!tex("h.choose n").contains("binom"));
    assert!(!tex("hx.choose k").contains("binom"));
    assert!(tex("n.choose k").contains("binom"));
}

#[test]
fn composition_keeps_the_order_lean_gave_it() {
    // For functors `F.comp G` is `F` first: only a function's own
    // composition is written with the ring.
    assert!(!tex("F.comp G").contains("circ"));
    assert!(tex("Function.comp f g").contains("f \\circ g"));
}

#[test]
fn a_hypothesis_name_is_set_as_a_name() {
    assert_eq!(names(&["h₁".to_string()]).as_deref(), Some("h_{1}"));
    assert_eq!(
        names(&["x".to_string(), "y".to_string()]).as_deref(),
        Some("x\\ y")
    );
    assert_eq!(names(&["hx".to_string()]).as_deref(), Some("\\mathit{hx}"));
    assert_eq!(
        names(&["inst✝¹".to_string()]).as_deref(),
        Some("\\mathit{inst}^{\\dagger1}")
    );
}

#[test]
fn a_term_too_long_or_too_deep_is_not_read() {
    let long = "x + ".repeat(4000) + "x";
    assert_eq!(term(&long), None);
    // A chain nests as deep as it is long; brackets, as deep as they go.
    let chain = "x + ".repeat(300) + "x";
    assert_eq!(term(&chain), None);
    let deep = "(".repeat(400) + "x" + &")".repeat(400);
    assert_eq!(term(&deep), None);
    let dots = "x".to_string() + &".a".repeat(300);
    assert!(term(&dots).is_some(), "a long name is one name");
    let fields = "(x)".to_string() + &".1".repeat(300);
    assert_eq!(term(&fields), None);
    let arrows = "a → ".repeat(300) + "a";
    assert_eq!(term(&arrows), None);
    // What is written by hand is well inside the limit.
    let sum = "x + ".repeat(30) + "x";
    assert!(term(&sum).is_some());
}

/// `lean` as TeX, where `defined` are known to be names of definitions.
#[track_caller]
fn tex_where(lean: &str, defined: &[&str]) -> String {
    let defined: Vec<String> = defined.iter().map(|name| name.to_string()).collect();
    pieces_where(lean, &defined)
        .unwrap_or_else(|| panic!("not read: {lean}"))
        .into_iter()
        .map(|piece| piece.tex)
        .collect::<Vec<_>>()
        .join(" | ")
}

/// A name that is defined is set upright whole, a variable slanted: the
/// `N` of `N.zero` was slanted and its `zero` upright, beside an `add`
/// slanted as a variable is.
#[test]
fn what_is_defined_is_set_upright() {
    let n = ["N", "add"];
    assert_eq!(
        tex_where("add N.zero n = n", &n),
        r"\mathrm{add}\ \mathrm{N}.\mathrm{zero}\ n = n"
    );
    assert_eq!(tex_where("N", &n), r"\mathrm{N}");
    // A namespace is no variable its names are asked of: this was `N + 1`,
    // applied to `n`.
    assert_eq!(
        tex_where("N.succ (add m n)", &n),
        r"\mathrm{N}.\mathrm{succ}\ (\mathrm{add}\ m\ n)"
    );
    assert_eq!(tex_where("@N.succ n", &n), tex_where("N.succ n", &n));
    // With nothing known, a name is what it reads as.
    assert_eq!(tex("add n m = n"), r"\mathit{add}\ n\ m = n");
    assert_eq!(tex("n.succ"), "n + 1");
    // A name the term binds is its variable, and mathematics' own
    // notation is kept.
    assert_eq!(tex_where("∀ add, add = add", &n), tex("∀ add, add = add"));
    assert_eq!(tex_where("Real.sqrt x", &["Real"]), tex("Real.sqrt x"));
    assert_eq!(
        tex_where("∑ i ∈ Finset.range n, i", &["Finset"]),
        tex("∑ i ∈ Finset.range n, i")
    );
    assert_eq!(tex_where("deriv f x", &["deriv"]), tex("deriv f x"));
}

/// A goal lists its variables: what else it speaks of is defined.
#[test]
fn a_goal_tells_what_is_defined_from_its_variables() {
    let defined = |goal: &str| defined_in(&crate::leanproof::parse_goal(goal));
    assert_eq!(defined("n : N\n⊢ add N.zero n = n"), ["N", "add"]);
    assert_eq!(
        defined("case succ\nn : N\nih : add N.zero n = n\n⊢ add N.zero n.succ = n.succ"),
        ["N", "add"]
    );
    // A functor, a hypothesis, a list: each is the goal's own.
    assert_eq!(
        defined("F : C ⥤ D\nhx : foo xs\nxs : List α\n⊢ F.obj X = bar hx"),
        ["List", "bar", "foo"]
    );
    // A polynomial's `X` is written as the variable it stands for.
    assert_eq!(defined("⊢ X ^ 2 = X * X"), Vec::<String>::new());
    // Universes and small letters tell nothing.
    assert_eq!(defined("α : Type u_1\n⊢ f a₁ = g u"), ["Type"]);
}
