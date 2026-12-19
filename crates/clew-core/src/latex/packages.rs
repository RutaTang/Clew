//! The commands of packages papers write their formulas with, said in ones a
//! typesetter of formulas knows: what `\dv{f}{x}` is where `physics` is
//! loaded.

/// What the package `name` defines, as a file that defines it is written.
pub(super) fn commands(name: &str) -> Option<&'static str> {
    Some(match name {
        "physics" | "physics2" => PHYSICS,
        "braket" => BRAKET,
        "commath" => COMMATH,
        "nicefrac" | "units" => NICEFRAC,
        "xfrac" | "faktor" => XFRAC,
        "slashed" => r"\newcommand{\slashed}[1]{\not{#1}}",
        "tensor" => TENSOR,
        "mathtools" => MATHTOOLS,
        "extarrows" => EXTARROWS,
        "stmaryrd" => STMARYRD,
        "wasysym" => {
            r"\newcommand{\ocircle}{\bigcirc}\newcommand{\Circle}{\bigcirc}\newcommand{\CIRCLE}{\bullet}\newcommand{\checked}{\checkmark}"
        }
        "unicode-math" => UNICODE_MATH,
        "upgreek" => UPGREEK,
        "gensymb" | "textcomp" => {
            r"\newcommand{\celsius}{{}^{\circ}\mathrm{C}}\newcommand{\ohm}{\Omega}\newcommand{\micro}{\mu}\newcommand{\perthousand}{‰}"
        }
        "tikz" => r"\newcommand{\tikzmark}[1]{}\newcommand{\tikzmarknode}[3][]{#3}",
        _ => return None,
    })
}

const PHYSICS: &str = r"
\NewDocumentCommand{\quantity}{s g o d() d||}{\IfNoValueF{#2}{\left\{#2\right\}}\IfNoValueF{#3}{\left[#3\right]}\IfNoValueF{#4}{\left(#4\right)}\IfNoValueF{#5}{\left|#5\right|}}
\let\qty\quantity
\NewDocumentCommand{\absolutevalue}{s m}{\left|#2\right|}
\let\abs\absolutevalue
\NewDocumentCommand{\norm}{s m}{\left\lVert #2\right\rVert}
\NewDocumentCommand{\evaluated}{s m}{\left.#2\right|}
\let\eval\evaluated
\NewDocumentCommand{\order}{s m}{\mathcal{O}\left(#2\right)}
\NewDocumentCommand{\commutator}{s m m}{\left[#2,#3\right]}
\let\comm\commutator
\NewDocumentCommand{\anticommutator}{s m m}{\left\{#2,#3\right\}}
\let\acomm\anticommutator
\let\poissonbracket\anticommutator
\let\pb\anticommutator
\NewDocumentCommand{\vectorbold}{s m}{\boldsymbol{#2}}
\let\vb\vectorbold
\NewDocumentCommand{\vectorarrow}{s m}{\vec{\boldsymbol{#2}}}
\let\va\vectorarrow
\NewDocumentCommand{\vectorunit}{s m}{\hat{\boldsymbol{#2}}}
\let\vu\vectorunit
\newcommand{\dotproduct}{\boldsymbol\cdot}
\let\vdot\dotproduct
\newcommand{\crossproduct}{\boldsymbol\times}
\let\cross\crossproduct
\let\cp\crossproduct
\newcommand{\gradient}{\boldsymbol\nabla}
\let\grad\gradient
\newcommand{\divergence}{\boldsymbol\nabla\boldsymbol\cdot}
\let\div\divergence
\newcommand{\curl}{\boldsymbol\nabla\boldsymbol\times}
\newcommand{\laplacian}{\nabla^2}
\newcommand{\tr}{\operatorname{tr}}
\newcommand{\Tr}{\operatorname{Tr}}
\newcommand{\trace}{\operatorname{tr}}
\newcommand{\Trace}{\operatorname{Tr}}
\newcommand{\rank}{\operatorname{rank}}
\newcommand{\erf}{\operatorname{erf}}
\newcommand{\Residue}{\operatorname{Res}}
\let\Res\Residue
\newcommand{\principalvalue}{\mathcal{P}}
\let\pv\principalvalue
\newcommand{\PV}{\operatorname{P.V.}}
\newcommand{\real}{\operatorname{Re}}
\newcommand{\imaginary}{\operatorname{Im}}
\newcommand{\qqtext}[1]{\quad\text{#1}\quad}
\let\qq\qqtext
\newcommand{\qcomma}{,\quad}
\let\qc\qcomma
\newcommand{\qcc}{\quad\text{c.c.}\quad}
\newcommand{\qif}{\quad\text{if}\quad}
\newcommand{\qthen}{\quad\text{then}\quad}
\newcommand{\qelse}{\quad\text{else}\quad}
\newcommand{\qotherwise}{\quad\text{otherwise}\quad}
\newcommand{\qunless}{\quad\text{unless}\quad}
\newcommand{\qgiven}{\quad\text{given}\quad}
\newcommand{\qusing}{\quad\text{using}\quad}
\newcommand{\qassume}{\quad\text{assume}\quad}
\newcommand{\qsince}{\quad\text{since}\quad}
\newcommand{\qlet}{\quad\text{let}\quad}
\newcommand{\qfor}{\quad\text{for}\quad}
\newcommand{\qall}{\quad\text{all}\quad}
\newcommand{\qeven}{\quad\text{even}\quad}
\newcommand{\qodd}{\quad\text{odd}\quad}
\newcommand{\qinteger}{\quad\text{integer}\quad}
\newcommand{\qand}{\quad\text{and}\quad}
\newcommand{\qor}{\quad\text{or}\quad}
\newcommand{\qas}{\quad\text{as}\quad}
\newcommand{\qin}{\quad\text{in}\quad}
\NewDocumentCommand{\differential}{o g d()}{\mathrm{d}\IfNoValueF{#1}{^{#1}}\IfNoValueF{#2}{#2}\IfNoValueF{#3}{\left(#3\right)}}
\let\dd\differential
\NewDocumentCommand{\derivative}{s o m g d()}{\IfNoValueTF{#4}{\frac{\mathrm{d}\IfNoValueF{#2}{^{#2}}}{\mathrm{d}#3\IfNoValueF{#2}{^{#2}}}}{\frac{\mathrm{d}\IfNoValueF{#2}{^{#2}}#3}{\mathrm{d}#4\IfNoValueF{#2}{^{#2}}}}\IfNoValueF{#5}{\left(#5\right)}}
\let\dv\derivative
\NewDocumentCommand{\partialderivative}{s o m g g d()}{\IfNoValueTF{#4}{\frac{\partial\IfNoValueF{#2}{^{#2}}}{\partial #3\IfNoValueF{#2}{^{#2}}}}{\IfNoValueTF{#5}{\frac{\partial\IfNoValueF{#2}{^{#2}}#3}{\partial #4\IfNoValueF{#2}{^{#2}}}}{\frac{\partial^2 #3}{\partial #4\partial #5}}}\IfNoValueF{#6}{\left(#6\right)}}
\let\pdv\partialderivative
\NewDocumentCommand{\functionalderivative}{s o m g d()}{\IfNoValueTF{#4}{\frac{\delta\IfNoValueF{#2}{^{#2}}}{\delta #3\IfNoValueF{#2}{^{#2}}}}{\frac{\delta\IfNoValueF{#2}{^{#2}}#3}{\delta #4\IfNoValueF{#2}{^{#2}}}}\IfNoValueF{#5}{\left(#5\right)}}
\let\fdv\functionalderivative
\newcommand{\variation}{\delta}
\let\var\variation
\NewDocumentCommand{\bra}{s m}{\left\langle #2\right|}
\NewDocumentCommand{\ket}{s m}{\left|#2\right\rangle}
\NewDocumentCommand{\innerproduct}{s m g}{\left\langle #2\middle|\IfNoValueTF{#3}{#2}{#3}\right\rangle}
\let\braket\innerproduct
\let\ip\innerproduct
\NewDocumentCommand{\outerproduct}{s m g}{\left|#2\right\rangle\!\left\langle \IfNoValueTF{#3}{#2}{#3}\right|}
\let\dyad\outerproduct
\let\ketbra\outerproduct
\let\op\outerproduct
\NewDocumentCommand{\expectationvalue}{s m g}{\IfNoValueTF{#3}{\left\langle #2\right\rangle}{\left\langle #3\middle|#2\middle|#3\right\rangle}}
\let\expval\expectationvalue
\let\ev\expectationvalue
\NewDocumentCommand{\matrixelement}{s m m m}{\left\langle #2\middle|#3\middle|#4\right\rangle}
\let\matrixel\matrixelement
\let\mel\matrixelement
\NewDocumentCommand{\matrixquantity}{s g o d() d||}{\IfNoValueF{#2}{\begin{matrix}#2\end{matrix}}\IfNoValueF{#3}{\begin{bmatrix}#3\end{bmatrix}}\IfNoValueF{#4}{\begin{pmatrix}#4\end{pmatrix}}\IfNoValueF{#5}{\begin{vmatrix}#5\end{vmatrix}}}
\let\mqty\matrixquantity
\let\smqty\matrixquantity
\newcommand{\pmqty}[1]{\begin{pmatrix}#1\end{pmatrix}}
\newcommand{\bmqty}[1]{\begin{bmatrix}#1\end{bmatrix}}
\newcommand{\vmqty}[1]{\begin{vmatrix}#1\end{vmatrix}}
\newcommand{\matrixdeterminant}[1]{\begin{vmatrix}#1\end{vmatrix}}
\let\mdet\matrixdeterminant
\let\smdet\matrixdeterminant
";

const BRAKET: &str = r"
\newcommand{\bra}[1]{\langle #1|}
\newcommand{\ket}[1]{|#1\rangle}
\newcommand{\braket}[1]{\langle #1\rangle}
\newcommand{\Bra}[1]{\left\langle #1\right|}
\newcommand{\Ket}[1]{\left|#1\right\rangle}
\newcommand{\Braket}[1]{\left\langle #1\right\rangle}
\newcommand{\set}[1]{\{#1\}}
\newcommand{\Set}[1]{\left\{#1\right\}}
";

const COMMATH: &str = r"
\newcommand{\dif}{\mathop{}\!\mathrm{d}}
\newcommand{\Dif}{\mathop{}\!\mathrm{D}}
\newcommand{\od}[3][]{\frac{\mathrm{d}^{#1}#2}{\mathrm{d}#3^{#1}}}
\newcommand{\pd}[3][]{\frac{\partial^{#1}#2}{\partial #3^{#1}}}
\newcommand{\tod}[3][]{\tfrac{\mathrm{d}^{#1}#2}{\mathrm{d}#3^{#1}}}
\newcommand{\tpd}[3][]{\tfrac{\partial^{#1}#2}{\partial #3^{#1}}}
\newcommand{\md}[6]{\frac{\partial^{#2}#1}{\partial #3^{#4}\partial #5^{#6}}}
\newcommand{\del}[2][]{\left(#2\right)}
\newcommand{\sbr}[2][]{\left[#2\right]}
\newcommand{\cbr}[2][]{\left\{#2\right\}}
\newcommand{\abs}[2][]{\left|#2\right|}
\newcommand{\norm}[2][]{\left\lVert #2\right\rVert}
\newcommand{\set}[2][]{\left\{#2\right\}}
\newcommand{\envert}[2][]{\left|#2\right|}
\newcommand{\enVert}[2][]{\left\lVert #2\right\rVert}
\newcommand{\intoo}[2][]{\left(#2\right)}
\newcommand{\intcc}[2][]{\left[#2\right]}
\newcommand{\intoc}[2][]{\left(#2\right]}
\newcommand{\intco}[2][]{\left[#2\right)}
\newcommand{\eval}[2][]{\left.#2\right|}
";

const NICEFRAC: &str = r"
\newcommand{\nicefrac}[3][]{\ensuremath{{}^{#2}\!/_{#3}}}
\newcommand{\unitfrac}[3][]{#1\,\ensuremath{{}^{\mathrm{#2}}\!/_{\mathrm{#3}}}}
\newcommand{\unit}[2][]{#1\,\ensuremath{\mathrm{#2}}}
";

const XFRAC: &str = r"
\newcommand{\sfrac}[3][]{\ensuremath{{}^{#2}\!/_{#3}}}
\newcommand{\faktor}[2]{\ensuremath{#1/#2}}
";

const TENSOR: &str = r"
\newcommand{\indices}[1]{#1}
\NewDocumentCommand{\tensor}{s o m m}{\IfNoValueF{#2}{{}#2}{#3}#4}
";

const MATHTOOLS: &str = r"
\newcommand{\smashoperator}[2][]{#2}
\newcommand{\splitfrac}[2]{\substack{#1\\#2}}
\newcommand{\splitdfrac}[2]{\substack{#1\\#2}}
\newcommand{\MoveEqLeft}[1][]{}
\newcommand{\shortintertext}[1]{\intertext{#1}}
\newcommand{\vdotswithin}[1]{\vdots}
\newcommand{\cramped}[2][]{#2}
\newcommand{\ADOcramp}{}
";

const EXTARROWS: &str = r"
\newcommand{\xlongleftarrow}[2][]{\xleftarrow[#1]{#2}}
\newcommand{\xlongrightarrow}[2][]{\xrightarrow[#1]{#2}}
\newcommand{\xLongleftarrow}[2][]{\xLeftarrow[#1]{#2}}
\newcommand{\xLongrightarrow}[2][]{\xRightarrow[#1]{#2}}
\newcommand{\xlongleftrightarrow}[2][]{\xleftrightarrow[#1]{#2}}
\newcommand{\xLongleftrightarrow}[2][]{\xLeftrightarrow[#1]{#2}}
";

const STMARYRD: &str = r"
\newcommand{\sslash}{\mathbin{/\mkern-6mu/}}
\newcommand{\bbslash}{\mathbin{\backslash\mkern-6mu\backslash}}
\newcommand{\trianglelefteqslant}{\trianglelefteq}
\newcommand{\trianglerighteqslant}{\trianglerighteq}
\newcommand{\varotimes}{\otimes}
\newcommand{\varoplus}{\oplus}
\newcommand{\varominus}{\ominus}
\newcommand{\varodot}{\odot}
\newcommand{\varoslash}{\oslash}
\newcommand{\varocircle}{\circledcirc}
\newcommand{\ocircle}{\circledcirc}
\newcommand{\obar}{\circleddash}
\newcommand{\llparenthesis}{(\mkern-3mu|}
\newcommand{\rrparenthesis}{|\mkern-3mu)}
\newcommand{\Lbag}{\lbrace\mkern-4mu|}
\newcommand{\Rbag}{|\mkern-4mu\rbrace}
\newcommand{\shortrightarrow}{\rightarrow}
\newcommand{\shortleftarrow}{\leftarrow}
\newcommand{\mapsfrom}{\mathrel{\leftarrow\mkern-3mu\shortmid}}
\newcommand{\longmapsfrom}{\mathrel{\longleftarrow\mkern-3mu\shortmid}}
\newcommand{\Mapsto}{\mathrel{\shortmid\mkern-3mu\Rightarrow}}
\newcommand{\Longmapsto}{\mathrel{\shortmid\mkern-3mu\Longrightarrow}}
\newcommand{\fatsemi}{\mathbin{;}}
\newcommand{\binampersand}{\mathbin{\&}}
\newcommand{\interleave}{\mathbin{|\mkern-3mu|\mkern-3mu|}}
\newcommand{\inplus}{\mathrel{\in\mkern-13mu+}}
\newcommand{\oblong}{\mathbin{\Box}}
\newcommand{\bigsqcap}{\mathop{\Large\sqcap}}
";

const UNICODE_MATH: &str = r"
\newcommand{\symrm}[1]{\mathrm{#1}}
\newcommand{\symup}[1]{\mathrm{#1}}
\newcommand{\symnormal}[1]{\mathnormal{#1}}
\newcommand{\symit}[1]{\mathit{#1}}
\newcommand{\symbf}[1]{\mathbf{#1}}
\newcommand{\symbfup}[1]{\mathbf{#1}}
\newcommand{\symbfit}[1]{\boldsymbol{#1}}
\newcommand{\symsf}[1]{\mathsf{#1}}
\newcommand{\symsfup}[1]{\mathsf{#1}}
\newcommand{\symsfit}[1]{\mathsf{#1}}
\newcommand{\symbfsf}[1]{\boldsymbol{\mathsf{#1}}}
\newcommand{\symbfsfup}[1]{\boldsymbol{\mathsf{#1}}}
\newcommand{\symbfsfit}[1]{\boldsymbol{\mathsf{#1}}}
\newcommand{\symtt}[1]{\mathtt{#1}}
\newcommand{\symbb}[1]{\mathbb{#1}}
\newcommand{\symcal}[1]{\mathcal{#1}}
\newcommand{\symbfcal}[1]{\boldsymbol{\mathcal{#1}}}
\newcommand{\symscr}[1]{\mathscr{#1}}
\newcommand{\symbfscr}[1]{\boldsymbol{\mathscr{#1}}}
\newcommand{\symfrak}[1]{\mathfrak{#1}}
\newcommand{\symbffrak}[1]{\boldsymbol{\mathfrak{#1}}}
\newcommand{\lBrack}{\llbracket}
\newcommand{\rBrack}{\rrbracket}
\newcommand{\BbbA}{\mathbb{A}}
\newcommand{\BbbC}{\mathbb{C}}
\newcommand{\BbbE}{\mathbb{E}}
\newcommand{\BbbF}{\mathbb{F}}
\newcommand{\BbbH}{\mathbb{H}}
\newcommand{\BbbN}{\mathbb{N}}
\newcommand{\BbbP}{\mathbb{P}}
\newcommand{\BbbQ}{\mathbb{Q}}
\newcommand{\BbbR}{\mathbb{R}}
\newcommand{\BbbZ}{\mathbb{Z}}
\newcommand{\upalpha}{\alpha}\newcommand{\upbeta}{\beta}\newcommand{\uppi}{\pi}
";

const UPGREEK: &str = r"
\newcommand{\upalpha}{\alpha}\newcommand{\upbeta}{\beta}\newcommand{\upgamma}{\gamma}
\newcommand{\updelta}{\delta}\newcommand{\upepsilon}{\epsilon}\newcommand{\upvarepsilon}{\varepsilon}
\newcommand{\upzeta}{\zeta}\newcommand{\upeta}{\eta}\newcommand{\uptheta}{\theta}
\newcommand{\upvartheta}{\vartheta}\newcommand{\upiota}{\iota}\newcommand{\upkappa}{\kappa}
\newcommand{\uplambda}{\lambda}\newcommand{\upmu}{\mu}\newcommand{\upnu}{\nu}
\newcommand{\upxi}{\xi}\newcommand{\uppi}{\pi}\newcommand{\upvarpi}{\varpi}
\newcommand{\uprho}{\rho}\newcommand{\upvarrho}{\varrho}\newcommand{\upsigma}{\sigma}
\newcommand{\upvarsigma}{\varsigma}\newcommand{\uptau}{\tau}\newcommand{\upupsilon}{\upsilon}
\newcommand{\upphi}{\phi}\newcommand{\upvarphi}{\varphi}\newcommand{\upchi}{\chi}
\newcommand{\uppsi}{\psi}\newcommand{\upomega}{\omega}
\newcommand{\Upgamma}{\Gamma}\newcommand{\Updelta}{\Delta}\newcommand{\Uptheta}{\Theta}
\newcommand{\Uplambda}{\Lambda}\newcommand{\Upxi}{\Xi}\newcommand{\Uppi}{\Pi}
\newcommand{\Upsigma}{\Sigma}\newcommand{\Upupsilon}{\Upsilon}\newcommand{\Upphi}{\Phi}
\newcommand{\Uppsi}{\Psi}\newcommand{\Upomega}{\Omega}
";

#[cfg(test)]
mod tests {
    use crate::latex::Commands;

    fn expanded(package: &str, formula: &str) -> String {
        let source = format!("\\usepackage{{{package}}}");
        Commands::of([source.as_str()]).expand(formula)
    }

    #[test]
    fn a_packages_commands_are_said_in_latexs_own() {
        let said: &[(&str, &str, &str)] = &[
            ("physics", r"\dv{f}{x}", r"\frac{\mathrm{d}f}{\mathrm{d}x}"),
            (
                "physics",
                r"\dv[2]{x}",
                r"\frac{\mathrm{d}^{2}}{\mathrm{d}x^{2}}",
            ),
            (
                "physics",
                r"\pdv{f}{x}{y}",
                r"\frac{\partial^2 f}{\partial x\partial y}",
            ),
            ("physics", r"\qty(a+b)", r"\left(a+b\right)"),
            (
                "physics",
                r"\ev{A}{\psi}",
                r"\left\langle \psi\middle|A\middle|\psi\right\rangle",
            ),
            (
                "physics",
                r"\dd{x} \dd[3]{x}",
                r"\mathrm{d}x \mathrm{d}^{3}x",
            ),
            (
                "physics",
                r"\mqty(a & b \\ c & d)",
                r"\begin{pmatrix}a & b \\ c & d\end{pmatrix}",
            ),
            ("braket", r"\braket{a|b}", r"\langle a|b\rangle"),
            (
                "commath",
                r"\od{y}{t}",
                r"\frac{\mathrm{d}^{}y}{\mathrm{d}t^{}}",
            ),
            ("nicefrac", r"\nicefrac12", r"\ensuremath{{}^{1}\!/_{2}}"),
            ("extarrows", r"\xLongrightarrow{a}", r"\xRightarrow[]{a}"),
            ("stmaryrd", r"A \sslash R", r"A \mathbin{/\mkern-6mu/} R"),
            ("unicode-math", r"\symbfit{x}", r"\boldsymbol{x}"),
            ("upgreek", r"\upmu x", r"\mu x"),
            ("tikz", r"a \tikzmark{b} c", r"a  c"),
        ];
        for (package, formula, tex) in said {
            assert_eq!(expanded(package, formula), *tex, "{package} {formula}");
        }
        // A project's own is the one that counts.
        let own = r"\newcommand{\abs}[1]{|#1|}\usepackage{physics}";
        assert_eq!(Commands::of([own]).expand(r"\abs{x}"), "|x|");
    }
}
