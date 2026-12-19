//! What stands at a place of a document, to one who points at it there: a
//! name that stands for something else — a label, a work, a command — the
//! file a line loads, the formula around it.

use std::ops::Range;

use super::{Names, Reference};
use crate::highlight::Lang;

/// What is pointed at, and the bytes it is written in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pointed {
    pub at: Range<usize>,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// A name used here, of something the project may have.
    Name(Reference),
    /// A label, given here.
    Label(String),
    /// A file or a package, as [`crate::imports::RawImport::module`] says
    /// it.
    File(String),
    /// A picture, by the name of its file.
    Picture(String),
    /// A formula.
    Formula {
        /// What is between its signs; of an environment, all of it.
        inside: Range<usize>,
        /// In a line of text, not on its own.
        inline: bool,
    },
}

/// What stands at byte `at` of `source`, a document of `lang`: the
/// innermost first, nothing for a place in plain text.
pub fn pointed(source: &str, lang: Lang, at: usize) -> Vec<Pointed> {
    match lang {
        Lang::Latex => crate::latex::pointed(source, at),
        Lang::Typst => crate::typst::pointed(source, at),
        _ => Vec::new(),
    }
}

/// The one of `references` whose name is written at byte `at`; `long` says
/// how many bytes it is written in.
pub(crate) fn reference_at(
    references: Vec<Reference>,
    at: usize,
    long: impl Fn(&Reference) -> usize,
) -> Option<Pointed> {
    references.into_iter().find_map(|reference| {
        let written = reference.at..reference.at + long(&reference);
        written.contains(&at).then_some(Pointed {
            at: written,
            what: What::Name(reference),
        })
    })
}

/// The environment `name`, used at `at`, as a name the project may define.
pub(crate) fn environment(name: &str, at: Range<usize>) -> Pointed {
    Pointed {
        what: What::Name(Reference {
            names: Names::Command,
            name: name.to_string(),
            at: at.start,
            on: None,
        }),
        at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What stands where `‸` is in `marked`, each with the text it is
    /// written in.
    fn at(marked: &str, lang: Lang) -> Vec<(String, What)> {
        let at = marked.find('‸').expect("a place");
        let source = marked.replace('‸', "");
        pointed(&source, lang, at)
            .into_iter()
            .map(|p| (source[p.at].to_string(), p.what))
            .collect()
    }

    fn name(names: Names, name: &str, at: usize) -> What {
        What::Name(Reference {
            names,
            name: name.to_string(),
            at,
            on: None,
        })
    }

    #[test]
    fn a_latex_name_is_pointed_at_whole() {
        assert_eq!(
            at(r"by \cref{eq:a, thm:m‸ain} and", Lang::Latex),
            [("thm:main".into(), name(Names::Label, "thm:main", 15))]
        );
        assert_eq!(
            at(r"see \cite[p.~2]{knu‸th84}.", Lang::Latex),
            [("knuth84".into(), name(Names::Work, "knuth84", 16))]
        );
        assert_eq!(
            at(r"\label{sec:‸intro}", Lang::Latex),
            [("sec:intro".into(), What::Label("sec:intro".into()))]
        );
        assert_eq!(
            at(r"\begin{lem‸ma}x\end{lemma}", Lang::Latex),
            [("lemma".into(), name(Names::Command, "lemma", 7))]
        );
        // Plain words, and a command every document has.
        assert_eq!(at(r"pl‸ain \emph{words}", Lang::Latex), []);
        assert_eq!(at(r"plain \em‸ph{words}", Lang::Latex), []);
    }

    #[test]
    fn a_latex_file_is_pointed_at_by_its_name() {
        let file = |module: &str| What::File(module.to_string());
        assert_eq!(
            at(r"\input{chapters/in‸tro}", Lang::Latex),
            [("chapters/intro".into(), file("chapters/intro"))]
        );
        assert_eq!(
            at("\\usepackage[x]{amsmath,\n  nor‸ms}", Lang::Latex),
            [("norms".into(), file("package:norms"))]
        );
        assert_eq!(
            at(r"\addbibresource{re‸fs.bib}", Lang::Latex),
            [("refs.bib".into(), file("bibliography:refs.bib"))]
        );
        assert_eq!(
            at(r"\includegraphics[width=3cm]{figs/pl‸ot.pdf}", Lang::Latex),
            [(
                "figs/plot.pdf".into(),
                What::Picture("figs/plot.pdf".into())
            )]
        );
    }

    #[test]
    fn a_latex_formula_is_around_what_is_in_it() {
        let found = at(r"so $\no‸rm{x} \le 1$ holds", Lang::Latex);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(
            found[0],
            (r"\norm".into(), name(Names::Command, r"\norm", 4))
        );
        assert_eq!(found[1].0, r"$\norm{x} \le 1$");
        assert!(matches!(&found[1].1, What::Formula { inline: true, .. }));
        // One of lines of its own: all of it, the array in it too.
        let source = "\\begin{equation}\n  a = \\begin{aligned} b‸ \\end{aligned}\n\\end{equation}";
        let found = at(source, Lang::Latex);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].0, source.replace('‸', ""));
        assert!(matches!(&found[0].1, What::Formula { inline: false, .. }));
        assert!(matches!(
            &at(r"\[ a‸ \]", Lang::Latex)[..],
            [(_, What::Formula { inline: false, .. })]
        ));
    }

    #[test]
    fn a_typst_name_is_pointed_at_whole() {
        assert_eq!(
            at("by @thm:m‸ain and", Lang::Typst),
            [("thm:main".into(), name(Names::Label, "thm:main", 4))]
        );
        assert_eq!(
            at("= Title <sec:in‸tro>", Lang::Typst),
            [("<sec:intro>".into(), What::Label("sec:intro".into()))]
        );
        assert_eq!(
            at("#cite(<knu‸th84>)", Lang::Typst),
            [("knuth84".into(), name(Names::Work, "knuth84", 7))]
        );
        // By the name it has where it is defined.
        assert_eq!(
            at("#import \"lib.typ\": theorem as thm\n#th‸m[x]", Lang::Typst),
            [("thm".into(), name(Names::Command, "theorem", 35))]
        );
        assert_eq!(at("pl‸ain words", Lang::Typst), []);
    }

    #[test]
    fn a_typst_file_and_a_formula_are_pointed_at() {
        assert_eq!(
            at("#include \"chapters/pr‸oofs.typ\"", Lang::Typst)[0].1,
            What::File("include:chapters/proofs.typ".into())
        );
        assert_eq!(
            at("#import \"li‸b.typ\": *", Lang::Typst)[0].1,
            What::File("lib.typ".into())
        );
        assert_eq!(
            at("#bibliography(\"re‸fs.bib\")", Lang::Typst)[0].1,
            What::File("bibliography:refs.bib".into())
        );
        assert_eq!(
            at("#figure(image(\"pl‸ot.svg\"), caption: [A])", Lang::Typst)[0].1,
            What::Picture("plot.svg".into())
        );
        let found = at("so $x^2 + no‸rm(y)$ holds", Lang::Typst);
        let formula = found.last().expect("a formula");
        assert_eq!(formula.0, "$x^2 + norm(y)$");
        assert!(matches!(formula.1, What::Formula { inline: true, .. }));
        let found = at("$ sum_(i=1)^n‸ i $", Lang::Typst);
        assert!(matches!(
            found.last().expect("a formula").1,
            What::Formula { inline: false, .. }
        ));
    }
}
