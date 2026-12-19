use super::*;

const NORMS: &str = r"
\newcommand{\norm}[1]{\left\lVert #1 \right\rVert} % of x
\newcommand{\R}{\mathbb R}
\newcommand\inner[2][2]{\langle #2 \rangle_{#1}}
\DeclareMathOperator*{\argmin}{arg\,min}
\DeclarePairedDelimiter{\abs}{\lvert}{\rvert}
\def\eps{\varepsilon}
\let\phi\varphi
\newenvironment{aside}[1]{\begin{quote}\textbf{#1}}{\end{quote}}
\newtheorem{thm}{Theorem}
\newcommand{\asks}{\@ifstar{a}{b}}
";

fn expanded(source: &str) -> String {
    Commands::of([NORMS]).expand(source)
}

#[test]
fn a_use_is_what_it_stands_for() {
    assert_eq!(
        expanded(r"$\norm{x} \in \R$"),
        r"$\left\lVert x \right\rVert \in \mathbb R$"
    );
    // Its first argument in brackets, or the one it is by itself.
    assert_eq!(expanded(r"\inner{x}"), r"\langle x \rangle_{2}");
    assert_eq!(expanded(r"\inner[p]{x}"), r"\langle x \rangle_{p}");
    // An argument with no braces is one letter, or one command.
    assert_eq!(expanded(r"\norm xy"), r"\left\lVert x \right\rVert y");
    assert_eq!(
        expanded(r"\norm\eps"),
        r"\left\lVert \varepsilon \right\rVert"
    );
    assert_eq!(expanded(r"\argmin_x"), r"\operatorname*{arg\,min}_x");
    assert_eq!(
        expanded(r"\abs{x}\abs*{y}"),
        r"\lvert x\rvert\left\lvert y\right\rvert"
    );
    assert_eq!(expanded(r"\phi(x)"), r"\varphi(x)");
    // What it ends with goes on into no letter after it.
    assert_eq!(
        expanded(r"{\eps}x \norm{\eps}x"),
        r"{\varepsilon}x \left\lVert \varepsilon \right\rVert x"
    );
}

#[test]
fn what_only_tex_can_say_stays() {
    assert_eq!(expanded(r"\norm"), r"\norm");
    assert_eq!(expanded(r"\verb|\norm{x}|"), r"\verb|\norm{x}|");
}

#[test]
fn an_environment_of_others_is_those() {
    assert_eq!(
        expanded(r"\begin{aside}{So}x\end{aside}"),
        r"\begin{quote}\textbf{So}x\end{quote}"
    );
    assert_eq!(Commands::of([NORMS]).title("thm"), Some("Theorem"));
    assert_eq!(expanded(r"\begin{thm}x\end{thm}"), r"\begin{thm}x\end{thm}");
}

#[test]
fn comments_and_definitions_are_left_out() {
    assert_eq!(expanded("a%b\n  c % d\n\ne"), "ac \n\ne");
    assert_eq!(expanded(r"\newcommand{\x}{y}z"), "z");
}

#[test]
fn one_made_of_itself_ends() {
    let commands = Commands::of([r"\newcommand{\a}{x\b}\newcommand{\b}{y\a}"]);
    assert!(commands.expand(r"\a").len() < 200);
    let commands = Commands::of([r"\renewcommand{\vec}[1]{\mathbf{\vec{#1}}}"]);
    assert!(commands.expand(r"\vec{x}").starts_with(r"\mathbf{"));
}

/// `source` after `definitions`, its uses read.
fn read_with(definitions: &str, source: &str) -> String {
    Commands::of([definitions]).expand(source)
}

#[test]
fn what_comes_next_is_asked() {
    assert_eq!(expanded(r"\asks{x}"), "b{x}");
    assert_eq!(expanded(r"\asks*{x}"), "a{x}");
    // HoTT's: each argument in turn, for as long as there is one.
    let chain = r"\def\prd#1{\@ifnextchar\bgroup{\prod_{(#1)}\prd}{\prod_{(#1)}}}";
    assert_eq!(
        read_with(chain, r"\prd{x:A}{y:B} C(x)"),
        r"\prod_{(x:A)}\prod_{(y:B)} C(x)"
    );
    // A space that is asked past is still there.
    let one = r"\newcommand{\f}{\@ifnextchar[{\g}{h}}\def\g[#1]{(#1)}";
    assert_eq!(read_with(one, r"\f[a] \f b"), "(a) h b");
}

#[test]
fn a_document_command_takes_what_it_says() {
    let sat = r"\DeclareDocumentCommand \Sat { t{/} m m o } {
        \IfBooleanTF{#1}{\IfNoValueTF {#4}{#2 \nvDash #3}{#2, #4 \nvDash #3}}{%
        \IfNoValueTF {#4}{#2 \vDash #3}{#2, #4 \vDash #3}}}";
    let sat = |source: &str| {
        read_with(sat, source)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(sat(r"\Sat{M}{A}"), r"M \vDash A");
    assert_eq!(sat(r"\Sat/{M}{A}[s]"), r"M, s \nvDash A");
    let given = |spec: &str, body: &str, source: &str| {
        let made = format!("\\NewDocumentCommand{{\\f}}{{{spec}}}{{{body}}}");
        read_with(&made, source)
    };
    assert_eq!(given("O{2} m", "#2^{#1}", r"\f{x} \f[3]{x}"), "x^{2} x^{3}");
    assert_eq!(
        given("s m", r"\IfBooleanT{#1}{*}#2", r"\f*{x} \f{x}"),
        "*x x"
    );
    assert_eq!(
        given("d() m", r"\IfValueT{#1}{#1:}#2", r"\f(a(b)c){x} \f{x}"),
        "a(b)c:x x"
    );
    assert_eq!(given("e{^_} m", "[#1|#2]#3", r"\f_1^2{x}"), "[2|1]x");
    assert_eq!(
        given("m g", r"#1\IfNoValueF{#2}{,#2}", r"\f{a}{b} \f{a} c"),
        "a,b a c"
    );
}

#[test]
fn a_delimiter_is_as_tall_as_it_is_asked_to_be() {
    let made = r"\DeclarePairedDelimiter\abs{\lvert}{\rvert}
        \providecommand\given{}
        \DeclarePairedDelimiterX\Set[1]\{\}{\renewcommand\given{\;\delimsize\vert\;}#1}";
    let made = |source: &str| read_with(made, source);
    assert_eq!(made(r"\abs{x}"), r"\lvert x\rvert");
    assert_eq!(made(r"\abs*{x}"), r"\left\lvert x\right\rvert");
    assert_eq!(made(r"\abs[\big]{x}"), r"\big\lvert x\big\rvert");
    assert_eq!(made(r"\Set{x \given y}"), r"\{x \;\vert\; y\}");
    assert_eq!(
        made(r"\Set*{x \given y}"),
        r"\left\{x \;\middle\vert\; y\right\}"
    );
}

#[test]
fn a_condition_is_decided_where_it_can_be() {
    let made = r"\newcommand{\f}[2][]{\ifx\relax#1\relax #2\else #2_{#1}\fi}
        \newcommand{\R}{\ifmmode\mathbb R\else$\mathbb R$\fi}
        \newcommand{\g}[1]{\ifthenelse{\equal{#1}{}}{none}{#1}}
        \newif\ifdraft \newif\iffinal \finaltrue";
    let made = |source: &str| read_with(made, source);
    assert_eq!(made(r"\f{x} \f[i]{x}"), " x  x_{i}");
    assert_eq!(
        made(r"\R and $\R$ and \[\R\]"),
        r"$\mathbb R$ and $\mathbb R$ and \[\mathbb R\]"
    );
    assert_eq!(made(r"\g{} \g{a}"), "none a");
    assert_eq!(made(r"\ifdraft a\else b\fi \iffinal c\else d\fi"), " b  c");
    // One nothing is known of is left, with its ends.
    assert_eq!(made(r"\ifodd1 a\else b\fi"), r"\ifodd1 a\else b\fi");
    assert_eq!(made(r"\ifdraft a"), r"\ifdraft a");
}

#[test]
fn a_definition_is_read_as_it_is_written() {
    let faces = r"\DeclareMathAlphabet{\mathbi}{OT1}{pplx}{b}{it}
        \DeclareMathAlphabet{\mathsfit}{T1}{cmss}{m}{sl}";
    assert_eq!(
        read_with(faces, r"\mathbi{x}\mathsfit y"),
        r"\boldsymbol{x}\mathsf{y}"
    );
    // What stands between its parameters ends them.
    let between = r"\def\pair(#1,#2){\langle #1|#2\rangle}\def\till#1;{[#1]}";
    assert_eq!(
        read_with(between, r"\pair(a b,c) \till x y; z"),
        r"\langle a b|c\rangle [x y] z"
    );
    assert_eq!(read_with(between, r"\pair{a}"), r"\pair{a}");
    // The name it goes by when another of it is made.
    let again = r"\let\oldvec\vec\renewcommand{\vec}[1]{\mathbf{\oldvec{#1}}}";
    assert_eq!(read_with(again, r"\vec{x}"), r"\mathbf{\vec{x}}");
    let last = r"\newcommandx{\g}[2][1=k]{#2_{#1}}";
    assert_eq!(read_with(last, r"\g{x}\g[j]{x}"), "x_{k}x_{j}");
    assert_eq!(
        read_with(r"\newcommand{\a}{\alpha}", r"\a\a"),
        r"\alpha\alpha"
    );
}

#[test]
fn what_grows_without_end_is_stopped() {
    let begun = std::time::Instant::now();
    let twice = r"\newcommand{\d}[1]{#1#1}";
    let deep = format!("{}x{}", r"\d{".repeat(60), "}".repeat(60));
    assert!(read_with(twice, &deep).len() < 4_000_000);
    let each = r"\newcommand{\a}{\b\b}\newcommand{\b}{\a\a}";
    read_with(each, r"\a");
    read_with(r"\def\f#1{\f{#1#1}}", r"\f{x}");
    read_with(r"\newif\ifd", &r"\ifd ".repeat(20_000));
    read_with(r"\newcommand{\o}[2][]{}", &r"\o[".repeat(20_000));
    assert!(begun.elapsed().as_secs() < 20, "{:?}", begun.elapsed());
}

/// A command that goes on for ever is left as it is, with what it is given,
/// and the rest is read; one a body makes of what it was is that, once.
#[test]
fn a_command_with_no_end_is_left_as_it_is() {
    let each = r"\newcommand{\a}{\b\b}\newcommand{\b}{\a\a}\newcommand{\c}{see}";
    assert_eq!(
        read_with(each, r"\c one \a two \b three \c."),
        r"see one \a two \a\a three see."
    );
    assert_eq!(read_with(r"\def\f#1{\f{#1#1}}", r"\f{x} y"), r"\f{xxxx} y");
    // As the Open Logic project finds its files: `\base` is what it was,
    // with a folder after it.
    let part = r"\DeclareDocumentCommand \piece { o m }{%
        \begingroup\edef\base{\base #1/}\take{\base #2}\endgroup}";
    assert_eq!(
        read_with(part, r"\piece[sets]{one} and").replace(char::is_whitespace, ""),
        r"\begingroup\take{sets/one}\endgroupand"
    );
    // TeX goes on for ever here, and so does it not.
    let itself = r"\newcommand{\g}{\def\h{\h x}\h}";
    assert!(read_with(itself, r"\g").len() < 200);
    let each_other = r"\newcommand{\g}{\def\h{\k}\def\k{\h}\h}";
    assert!(read_with(each_other, r"\g").len() < 200);
    // Many uses of one command are no such thing.
    let many = read_with(r"\newcommand{\x}{y}", &r"\x ".repeat(20_000));
    assert_eq!(many.matches('y').count(), 20_000);
}

/// Of two texts a choice is made between, one is read: the first, where
/// nothing here says which, if it says anything.
#[test]
fn an_undecided_choice_is_its_first_text() {
    let read = |source: &str| read_with(r"\newtoggle{draft}", source);
    assert_eq!(
        read(r"\iftoggle{draft}{a}{b} \iftoggle{other}{c}{d}"),
        "b c"
    );
    assert_eq!(
        read(r"\iftoggle{other}{}{d} \ifnumgreater{\value{page}}{1}{e}{f}."),
        "d e."
    );
    assert_eq!(
        read(r"\ifthenelse{\value{x}>3}{many}{few} \IfFileExists{a.tex}{a}{}"),
        "many a"
    );
    // By a list of tags, as the Open Logic project chooses its texts.
    let tag = r"\newcommand{\iftagtext}{}\newcommand{\iftag}[3]
        {\def\iftagtext{#3}%
         \def\do##1{%
           \iftoggle{##1}{\def\iftagtext{#2}}{}}%
         \docsvlist{#1}%
         \iftagtext}";
    let said = read_with(tag, r"\iftag{prfSC, prfND}{with it}{without}.");
    assert_eq!(said.trim(), "with it.");
    assert_eq!(
        read_with("", r"\forcsvlist{\emph}{one, {b, c}}"),
        r"\emph{one}\emph{{b, c}}"
    );
}

/// What takes a file in is left as it is written, for the file to be found
/// by it.
#[test]
fn a_command_that_takes_a_file_in_is_kept() {
    let own =
        r"\newcommand{\olimport}[2][]{\subfile{#1/#2}}\newcommand{\userinput}[1]{\texttt{#1}}";
    assert_eq!(
        read_with(own, r"\olimport[sets]{one} \userinput{ls}"),
        r"\olimport[sets]{one} \texttt{ls}"
    );
}

#[test]
fn a_command_alone_is_one_argument() {
    let made = r"\newcommand{\a}{x+1}\newcommand{\v}[1]{\mathbf{#1}}\newcommand{\two}{A \\ B}";
    let made = |source: &str| read_with(made, source);
    assert_eq!(
        made(r"\frac\a 2 \frac{1}\a"),
        r"\frac{x+1}{2} \frac{1}{x+1}"
    );
    assert_eq!(
        made(r"\hat\v{y} \sqrt[3]\a \sqrt\v y"),
        r"\hat{\mathbf{y}} \sqrt[3]{x+1} \sqrt{\mathbf{y}}"
    );
    assert_eq!(
        made(r"\inferrule*[right=R]\two{C}"),
        r"\inferrule*[right=R]{A \\ B}{C}"
    );
    // What is right is as it was written.
    assert_eq!(
        made(r"\frac12 \hat{\a} \hat x_\a"),
        r"\frac12 \hat{x+1} \hat x_x+1"
    );
}
