use super::*;

/// By hand: the document `TYPESET_FILE` of the project `TYPESET_DIR`, made
/// with the programs of this computer, and what is said of it.
#[test]
#[ignore = "compiles a real document with this computer's programs"]
fn a_real_document_is_made() {
    let root = PathBuf::from(std::env::var_os("TYPESET_DIR").expect("TYPESET_DIR"));
    let file = std::env::var("TYPESET_FILE").unwrap_or("main.tex".into());
    let words = std::env::var("TYPESET_ARGS").unwrap_or_default();
    let args: Vec<String> = words.split_whitespace().map(String::from).collect();
    let given = Given {
        args: &args,
        ..Default::default()
    };
    let task = clew_protocol::ProjectTask::Main { file };
    let started = std::time::Instant::now();
    let end = crate::tasks::run_given(
        &root,
        &task,
        &LanguageChoices::default(),
        &given,
        &mut |line, error| println!("{}{line}", if error { "E " } else { "  " }),
        &AtomicBool::new(false),
    );
    println!("{end:?} in {:?}", started.elapsed());
}

/// The files of a project, written; and its root, as the disk names it.
fn project(tag: &str, files: &[(&str, &str)]) -> (crate::testutil::TempDir, PathBuf) {
    let dir = crate::testutil::TempDir::new(tag);
    for (rel, text) in files {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let root = std::fs::canonicalize(dir.path()).unwrap();
    (dir, root)
}

fn known(source: &str) -> Known {
    let (_dir, root) = project("typeset-engine", &[("main.tex", source)]);
    engine(&parts(&root, &root.join("main.tex"), "latex"))
}

#[test]
fn the_compiler_is_the_one_the_document_is_written_for() {
    let up = Engine::Ptex { up: true };
    let cases: &[(&str, Known)] = &[
        // Said at its top, as editors write it.
        (
            "% !TEX program = xelatex\n\\documentclass{article}",
            Known::Said(Engine::Xe),
        ),
        (
            "%!TeX TS-program = LuaLaTeX\n\\documentclass{article}",
            Known::Said(Engine::Lua),
        ),
        (
            "% !TeX TXS-program:compile = txs:///pdflatex/[--shell-escape]\n\\documentclass{ctexart}",
            Known::Said(Engine::Pdf),
        ),
        (
            "% arara: xelatex: { shell: yes }\n\\documentclass{article}",
            Known::Said(Engine::Xe),
        ),
        (
            "%%% TeX-engine: luatex\n\\documentclass{article}",
            Known::Said(Engine::Lua),
        ),
        (
            "% !BIB program = biber\n\\documentclass{article}",
            Known::Usual,
        ),
        // By its class's options, its class, the packages it loads.
        (
            "\\documentclass[uplatex, dvipdfmx]{jsarticle}",
            Known::Said(up),
        ),
        ("\\documentclass[uplatex]{jlreq}", Known::Said(up)),
        ("\\documentclass{jlreq}", Known::Needed(Engine::Lua)),
        (
            "\\documentclass{jsarticle}\n\\usepackage{url}",
            Known::Needed(Engine::Ptex { up: false }),
        ),
        ("\\documentclass{ujarticle}", Known::Needed(up)),
        ("\\documentclass[UTF8]{ctexart}", Known::Needed(Engine::Xe)),
        (
            "\\documentclass{article}\n\\usepackage{amsmath, fontspec}",
            Known::Needed(Engine::Xe),
        ),
        (
            "\\documentclass{article}\n\\usepackage{fontspec}\n\\usepackage{luacode}",
            Known::Needed(Engine::Lua),
        ),
        (
            "\\documentclass{article}\n\\directlua{tex.print(1)}",
            Known::Needed(Engine::Lua),
        ),
        (
            "\\documentclass{article}\n\\usepackage{amsmath}",
            Known::Usual,
        ),
        // What is commented out is not loaded.
        (
            "\\documentclass{article}\n% \\usepackage{fontspec}",
            Known::Usual,
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(known(source), *expected, "{source}");
    }
}

/// A package is loaded by the document whichever of its files says so: its
/// preamble, its own class.
#[test]
fn a_preambles_packages_are_the_documents() {
    let (_dir, root) = project(
        "typeset-preamble",
        &[
            (
                "main.tex",
                "\\documentclass{house}\n\\input{parts/preamble}\n",
            ),
            ("parts/preamble.tex", "\\usepackage{amsmath}\n"),
            (
                "house.cls",
                "\\LoadClass{article}\n\\RequirePackage{fontspec}\n",
            ),
        ],
    );
    let parts = parts(&root, &root.join("main.tex"), "latex");
    let names: Vec<_> = parts
        .iter()
        .map(|part| part.path.strip_prefix(&root).unwrap().to_owned())
        .collect();
    assert_eq!(
        names,
        ["main.tex", "house.cls", "parts/preamble.tex"].map(PathBuf::from)
    );
    assert_eq!(engine(&parts), Known::Needed(Engine::Xe));
}

/// latexmk is told a compiler where nothing else tells it: not over the
/// project's settings, and over the reader's own for a document that runs
/// in no other.
#[test]
fn a_projects_own_settings_choose_the_compiler() {
    assert!(sets_mode("# mode\n  $pdf_mode=5;\n"));
    assert!(sets_mode("$pdf_mode = 1; $out_dir = 'build';"));
    assert!(!sets_mode("# $pdf_mode = 5;"));
    assert!(!sets_mode("$pdf_mode = 0;"));
    assert!(!sets_mode("$pdflatex = 'xelatex %O %S';"));
    assert!(!sets_mode("print $pdf_mode;"));

    let (_a, plain) = project("typeset-plain", &[("main.tex", "")]);
    let (_b, set) = project("typeset-set", &[(".latexmkrc", "$pdf_mode = 4;\n")]);
    let told =
        |known, folder: &Path, home: &Path| latexmk_mode(known, folder, Some(home)).join(" ");
    // (A reader's `XDG_CONFIG_HOME` is theirs, not this test's.)
    let _env = crate::testutil::EnvVars::new().remove("XDG_CONFIG_HOME");
    let xe = Engine::Xe;
    assert_eq!(told(Known::Usual, &plain, &plain), "-pdf");
    assert_eq!(told(Known::Usual, &set, &plain), "");
    assert_eq!(told(Known::Usual, &plain, &set), "");
    assert_eq!(told(Known::Needed(xe), &plain, &set), "-xelatex");
    assert_eq!(told(Known::Needed(xe), &set, &plain), "");
    assert_eq!(told(Known::Said(xe), &set, &set), "-xelatex");
    let ptex = told(Known::Said(Engine::Ptex { up: true }), &plain, &plain);
    assert!(
        ptex.starts_with("-pdfdvi -latex=uplatex %O %S -e "),
        "{ptex}"
    );
}

/// A document is compiled in its own folder — or in the one above it that
/// its paths are written from; and a class kept above is found.
#[test]
fn a_document_is_compiled_where_its_paths_are_written_from() {
    let (_dir, root) = project(
        "typeset-folder",
        &[
            ("paper/main.tex", "\\documentclass{house}\n\\input{one}\n"),
            ("paper/one.tex", ""),
            (
                "slides/talk.tex",
                "\\documentclass{beamer}\n\\input{slides/one}\n\\includegraphics[width=2cm]{img/a}\n",
            ),
            ("slides/one.tex", ""),
            ("img/a.png", ""),
            ("notes/note.tex", "\\documentclass{article}\n"),
            ("house.cls", "\\LoadClass{article}\n"),
            ("latexmkrc", "$out_dir = 'build';\n"),
        ],
    );
    let folder = |rel: &str| {
        let parts = parts(&root, &root.join(rel), "latex");
        let folder = compiled_in(&root, &parts[0]);
        let inputs = inputs(&root, &folder, &parts);
        (folder, inputs)
    };
    let (paper, found) = folder("paper/main.tex");
    assert_eq!(paper, root.join("paper"));
    let (name, dirs) = &found[0];
    assert_eq!(name, "TEXINPUTS");
    let dirs: Vec<PathBuf> = std::env::split_paths(dirs).collect();
    assert_eq!(dirs[..2], [PathBuf::from("."), root.clone()]);
    // (The last is nothing: the distribution's folders are looked in too.)
    assert_eq!(dirs.last(), Some(&PathBuf::new()));

    assert_eq!(folder("slides/talk.tex"), (root.clone(), Vec::new()));
    // Nothing says: where latexmk's settings are.
    assert_eq!(folder("notes/note.tex"), (root.clone(), Vec::new()));

    assert_eq!(
        named_in(&root, &root.join("slides/talk.tex")),
        "slides/talk.tex"
    );
    assert_eq!(named_in(&root, &root.join("-a.tex")), "./-a.tex");
    let outside = named_in(&root.join("paper"), &root.join("house.cls"));
    assert_eq!(Path::new(&outside), root.join("house.cls"));
}

#[test]
fn a_runs_last_line_names_the_pdf() {
    let cases = [
        (
            "Output written on main.pdf (1 page, 93149 bytes).",
            Some("main.pdf"),
        ),
        (
            "Output written on out dir/my (1).pdf (47 pages).",
            Some("out dir/my (1).pdf"),
        ),
        ("Output written on paper/main.pdf.", Some("paper/main.pdf")),
        ("build/main.pdf is up to date.", Some("build/main.pdf")),
        ("Output written on main.xdv (1 page, 1124 bytes).", None),
        ("Output written on pages.", None),
        ("typst compile main.typ", None),
        ("", None),
    ];
    for (line, expected) in cases {
        assert_eq!(pdf_named(line), expected, "{line}");
    }
}

/// What is said of a run that writes `lines`, errors marked `E`, and what
/// it left.
fn heard(lines: &str, well: bool) -> (Vec<String>, Left) {
    let mut said = Vec::new();
    let mut say = |line: &str, error: bool| {
        said.push(match error {
            true => format!("E {line}"),
            false => line.to_string(),
        });
    };
    let mut run = Heard::new(&mut say);
    for line in lines.lines() {
        run.line(line, false);
    }
    let left = run.end(well);
    (said, left)
}

/// latexmk 4.83's own lines, a paper's three passes cut down to what is
/// read of them.
#[test]
fn a_run_is_heard_by_its_steps_its_errors_and_its_last_warnings() {
    let pass = |warnings: &str| {
        format!(
            "------------
Running 'pdflatex  -interaction=nonstopmode -file-line-error -recorder -output-directory=\"build\"  \"main.tex\"'
------------
This is pdfTeX, Version 3.141592653-2.6-1.40.26 (TeX Live 2024)
(./main.tex
LaTeX2e <2023-11-01> patch level 1
(/usr/local/texlive/2024/texmf-dist/tex/latex/base/article.cls
Document Class: article 2023/05/17 v1.4n Standard LaTeX document class
{warnings}
./proofs.tex:2: LaTeX Error: Environment proof undefined.

See the LaTeX manual or LaTeX Companion for explanation.
Type  H <return>  for immediate help.
 ...                                              
                                                  
l.2 \\begin{{proof}}
                 [Proof of \\ref{{thm:main}}]

Overfull \\hbox (12.3pt too wide) in paragraph at lines 5--6
[1]
Output written on build/main.pdf (1 page, 89494 bytes).
Transcript written on build/main.log.
Latexmk: Log file says output to 'build/main.pdf'
"
        )
    };
    let first = pass(
        "
LaTeX Warning: Citation `knuth84' on page 1 undefined on input line 7.


LaTeX Warning: Label(s) may have changed. Rerun to get cross-references right.
",
    );
    let last = pass(
        "
LaTeX Font Warning: Font shape `OT1/cmss/m/sc' undefined
(Font)              using `OT1/cmss/m/n' instead on input line 12.


Package hyperref Warning: Token not allowed in a PDF string (Unicode):
(hyperref)                removing `math shift' on input line 7.


Package hyperref Warning: Token not allowed in a PDF string (Unicode):
(hyperref)                removing `math shift' on input line 7.


LaTeX Warning: Reference `sec:nothing' on page 1 undefined on input line 16.

LaTeX Warning: There were undefined references.
",
    );
    let bibtex = "------------
Running 'bibtex  \"main.aux\"'
------------
This is BibTeX, Version 0.99d (TeX Live 2024)
The top-level auxiliary file: main.aux
The style file: plain.bst
Database file #1: refs.bib
Warning--I didn't find a database entry for \"nobody\"
(There was 1 warning)
";
    let (said, left) = heard(&format!("{first}{bibtex}{last}"), false);
    assert_eq!(
        said,
        [
            "pdflatex -output-directory=build main.tex",
            "E ./proofs.tex:2: LaTeX Error: Environment proof undefined.",
            "E l.2 \\begin{proof}",
            "E                  [Proof of \\ref{thm:main}]",
            "bibtex main.aux",
            "pdflatex -output-directory=build main.tex",
            "Warning--I didn't find a database entry for \"nobody\"",
            "Package hyperref Warning: Token not allowed in a PDF string (Unicode): removing `math shift' on input line 7.",
            "LaTeX Warning: Reference `sec:nothing' on page 1 undefined on input line 16.",
        ]
    );
    let expected = Left {
        file: Some("build/main.pdf".into()),
        about: "1 page, 89494 bytes".into(),
        kept: false,
    };
    assert_eq!(left, expected);
}

/// BibTeX run before there is anything for it to read, as latexmk does
/// where the `.aux` alone was cleared, then run again and content: only
/// what it says the last time is so. Each list of works has its own.
#[test]
fn what_a_later_run_settled_is_not_said() {
    let (said, _) = heard(
        "Running 'bibtex  \"main.aux\"'
This is BibTeX, Version 0.99d (TeX Live 2024)
I found no \\citation commands---while reading file main.aux
(There were 3 error messages)
Running 'bibtex  \"one.aux\"'
I couldn't open database file nope.bib
---line 5 of file one.aux
Running 'pdflatex main.tex'
Running 'bibtex  \"main.aux\"'
Warning--empty journal in a
--line 3 of file refs.bib
",
        false,
    );
    assert_eq!(
        said,
        [
            "bibtex main.aux",
            "bibtex one.aux",
            "pdflatex main.tex",
            "bibtex main.aux",
            "E I couldn't open database file nope.bib",
            "E ---line 5 of file one.aux",
            "Warning--empty journal in a",
            "--line 3 of file refs.bib",
        ]
    );
}

/// An error with no line of its own in the source, then the one that ends
/// the run; and one inside a command, which the line above names.
#[test]
fn an_error_is_said_with_where_it_is_and_no_advice() {
    let (said, _) = heard(
        "Running 'pdflatex main.tex'
! LaTeX Error: File `missing.tex' not found.

Type X to quit or <RETURN> to proceed,
or enter new name. (Default extension: tex)

Enter file name: 
./main.tex:9: Emergency stop.
<read *> 
         
l.9 \\input{missing}
                   ^^M
./main.tex:9:  ==> Fatal error occurred, no output PDF file produced!
Transcript written on main.log.
Running 'pdflatex main.tex'
./my paper.tex:12: Undefined control sequence.
\\foo ->\\bar 
            x
l.12 \\foo
         
C:\\tex\\main.tex:3: Extra }, or forgotten \\endgroup.
l.3 a}
      See the rest of it.
(/usr/local/share/a.sty: 12)
",
        false,
    );
    assert_eq!(
        said,
        [
            "pdflatex main.tex",
            "E ! LaTeX Error: File `missing.tex' not found.",
            "E ./main.tex:9: Emergency stop.",
            "E l.9 \\input{missing}",
            "E ./main.tex:9:  ==> Fatal error occurred, no output PDF file produced!",
            "pdflatex main.tex",
            "E ./my paper.tex:12: Undefined control sequence.",
            "E \\foo ->\\bar",
            "E             x",
            "E l.12 \\foo",
            "E C:\\tex\\main.tex:3: Extra }, or forgotten \\endgroup.",
            "E l.3 a}",
            "E       See the rest of it.",
        ]
    );
}

/// XeTeX's own output is no PDF: the driver's is. A run with nothing to do
/// says so. One that fails with no error to show is said as it was written.
#[test]
fn a_run_leaves_the_pdf_it_names() {
    let (said, left) = heard(
        "Running 'xelatex  -no-pdf -interaction=nonstopmode  \"main.tex\"'
Output written on main.xdv (2 pages, 1124 bytes).
Latexmk: Log file says output to 'main.xdv'
Running 'xdvipdfmx -E -o \"main.pdf\"  \"main.xdv\"'
main.xdv -> main.pdf
[1][2]
xdvipdfmx:warning: Image format conversion not enabled.
5965 bytes written
Latexmk: All targets (main.xdv my build/main.pdf) are up-to-date
",
        true,
    );
    assert_eq!(
        said,
        [
            "xelatex -no-pdf main.tex",
            "xdvipdfmx -E -o main.pdf main.xdv",
            "xdvipdfmx:warning: Image format conversion not enabled.",
        ]
    );
    assert_eq!(left.file.as_deref(), Some("my build/main.pdf"));
    assert_eq!((left.about.as_str(), left.kept), ("2 pages", false));

    let (said, left) = heard(
        "Rc files read:
  NONE
Latexmk: This is Latexmk, John Collins, 31 Jan. 2024. Version 4.83.
Latexmk: Nothing to do for 'main.tex'.
Latexmk: All targets (main.pdf) are up-to-date
",
        true,
    );
    assert_eq!(said, [""; 0]);
    assert_eq!((left.file.as_deref(), left.kept), (Some("main.pdf"), true));

    let (said, _) = heard(
        "Latexmk: Could not find file 'main.tex'.\nSo stopped.\n",
        false,
    );
    assert_eq!(
        said,
        ["Latexmk: Could not find file 'main.tex'.", "So stopped."]
    );
}

/// Programs of these names that do what their scripts say, and where they
/// are.
#[cfg(unix)]
fn programs(root: &Path, scripts: &[(&str, &str)]) -> std::ffi::OsString {
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for (name, script) in scripts {
        crate::testutil::write_script(&bin.join(name), script);
    }
    bin.into_os_string()
}

/// `file` of the project at `root` made by the programs on `search`, and
/// what is said of it, errors marked `E`.
#[cfg(unix)]
fn made(
    root: &Path,
    file: &str,
    search: &OsStr,
    args: &[&str],
) -> (Result<RunEnd, String>, Vec<String>) {
    let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    let given = Given {
        args: &args,
        ..Default::default()
    };
    let mut said = Vec::new();
    let mut say = |line: &str, error: bool| {
        said.push(match error {
            true => format!("E {line}"),
            false => line.to_string(),
        });
    };
    // As Run asks for it.
    let task = clew_protocol::ProjectTask::Main { file: file.into() };
    let choices = LanguageChoices::default();
    let cancel = AtomicBool::new(false);
    let end = crate::tasks::run_task(root, &task, &choices, &given, &mut say, &cancel, search);
    (end, said)
}

/// latexmk says of a document that failed the run before, and has not
/// changed since, only that it failed: it is asked for the errors again.
#[cfg(unix)]
#[test]
fn a_failed_documents_errors_are_said_every_time() {
    let (_dir, root) = project(
        "typeset-again",
        &[("main.tex", "\\documentclass{article}\n")],
    );
    let search = programs(
        &root,
        &[(
            "latexmk",
            r#"case "$*" in
*-g*) echo "Running 'pdflatex main.tex'"
  echo "./main.tex:5: Undefined control sequence."
  printf '%s\n' 'l.5 \foo'
  echo
  echo "Output written on main.pdf (1 page, 9 bytes)."
  echo pdf > main.pdf ;;
*) echo "Latexmk: Nothing to do for 'main.tex'."
  echo "Latexmk: All targets (main.pdf) are up-to-date"
  echo "Collected error summary (may duplicate other messages):"
  echo "  pdflatex: gave an error in previous invocation of latexmk." ;;
esac
exit 12"#,
        )],
    );
    let (end, said) = made(&root, "main.tex", &search, &[]);
    assert_eq!(end, Ok(RunEnd::Exited(12)));
    assert_eq!(
        said,
        [
            "pdflatex main.tex",
            "E ./main.tex:5: Undefined control sequence.",
            "E l.5 \\foo",
            "Output written on main.pdf (1 page, 9 bytes).",
        ]
    );
}

/// With no latexmk, the compiler runs again for its references, and the
/// bibliography's program between — the reader's own arguments before the
/// file, which is the last TeX reads. (The stand-in counts its runs with
/// the shell alone: a `grep` is looked up on the `PATH` in place, which
/// is another test's folder at times, and a count that came out empty
/// asked for one run fewer.)
#[cfg(unix)]
#[test]
fn with_no_latexmk_the_compiler_runs_as_often_as_it_must() {
    let (_dir, root) = project(
        "typeset-passes",
        &[
            (
                "paper/main.tex",
                "\\documentclass{article}\n\\bibliography{refs}\n",
            ),
            ("note.tex", "\\documentclass{article}\n"),
        ],
    );
    let search = programs(
        &root,
        &[
            (
                "pdflatex",
                r#"for name; do :; done
stem="${name%.tex}"
case "$stem" in
main) printf '%s\n' '\bibdata{refs}' > main.aux ;;
*) echo > "$stem.aux" ;;
esac
echo "LaTeX Warning: Citation 'a' on page 1 undefined on input line 2."
echo run >> "$stem.runs"
runs=0
while read -r _; do runs=$((runs + 1)); done < "$stem.runs"
if [ "$runs" -lt 4 ] && [ "$stem" = main ]; then
  echo "LaTeX Warning: Label(s) may have changed. Rerun to get cross-references right."
fi
echo pdf > "$stem.pdf"
echo "Output written on $stem.pdf (1 page, 4 bytes).""#,
            ),
            ("bibtex", "echo 'Warning--empty journal in a'"),
        ],
    );
    let (end, said) = made(&root, "paper/main.tex", &search, &["-shell-escape"]);
    assert_eq!(end, Ok(RunEnd::Exited(0)));
    assert_eq!(
        said,
        [
            "pdflatex -shell-escape main.tex",
            "bibtex main",
            "pdflatex -shell-escape main.tex",
            "pdflatex -shell-escape main.tex",
            "pdflatex -shell-escape main.tex",
            "Warning--empty journal in a",
            "LaTeX Warning: Citation 'a' on page 1 undefined on input line 2.",
            "Output written on paper/main.pdf (1 page, 4 bytes).",
        ]
    );
    let (_, said) = made(&root, "note.tex", &search, &[]);
    assert_eq!(said[..2], ["pdflatex note.tex", "pdflatex note.tex"]);
}

/// A computer with no TeX, one without the compiler this document needs,
/// and one with Tectonic alone.
#[cfg(unix)]
#[test]
fn a_missing_compiler_is_named() {
    let (_dir, root) = project(
        "typeset-none",
        &[
            (
                "main.tex",
                "\\documentclass{article}\n\\usepackage{fontspec}\n",
            ),
            ("main.typ", "= A\n"),
        ],
    );
    let none = programs(&root, &[]);
    let (end, _) = made(&root, "main.tex", &none, &[]);
    assert_eq!(
        end,
        Err("LaTeX wasn't found here. Install TeX Live, MiKTeX or Tectonic.".to_string())
    );
    let search = programs(
        &root,
        &[(
            "tectonic",
            "echo 'note: Writing `main.pdf` (1 KiB)'; echo pdf > main.pdf",
        )],
    );
    let (end, said) = made(&root, "main.tex", &search, &[]);
    assert_eq!(end, Ok(RunEnd::Exited(0)));
    assert_eq!(
        said,
        [
            "tectonic main.tex",
            "note: Writing `main.pdf` (1 KiB)",
            "Output written on main.pdf.",
        ]
    );
    std::fs::remove_file(root.join("bin/tectonic")).unwrap();
    let search = programs(&root, &[("pdflatex", "exit 1")]);
    let (end, _) = made(&root, "main.tex", &search, &[]);
    assert_eq!(end, Err("xelatex wasn't found here.".to_string()));
}

/// Typst reads no file outside the root it is given: the project's — or
/// the folder the document's own paths begin at.
#[cfg(unix)]
#[test]
fn a_typst_document_is_given_the_root_its_paths_begin_at() {
    let (_dir, root) = project(
        "typeset-typst",
        &[
            ("thesis/main.typ", "#import \"../lib.typ\": f\n= One\n"),
            ("lib.typ", "#let f = 1\n"),
            ("slides/main.typ", "#include \"one.typ\"\n"),
            ("slides/one.typ", "#image(\"/img/a.svg\")\n"),
            ("slides/img/a.svg", ""),
            ("fonts/Own.otf", ""),
        ],
    );
    let search = programs(
        &root,
        &[(
            "typst",
            r#"for arg; do echo "$arg"; done
echo "error: one" >&2
for name in *.typ; do echo pdf > "${name%.typ}.pdf"; done"#,
        )],
    );
    let _env = crate::testutil::EnvVars::new().set("NO_COLOR", "1");
    let fonts = root.join("fonts").to_string_lossy().into_owned();
    let (end, said) = made(&root, "thesis/main.typ", &search, &[]);
    assert_eq!(end, Ok(RunEnd::Exited(0)));
    let mut heard = vec![
        "typst compile main.typ",
        "compile",
        "--root",
        root.to_str().unwrap(),
        "--font-path",
        &fonts,
        "main.typ",
    ];
    // (The two streams are read apart.)
    let (errors, lines): (Vec<_>, Vec<_>) = said.iter().partition(|line| line.starts_with("E "));
    assert_eq!(errors, ["E error: one"]);
    assert_eq!(lines[..7], heard);
    assert_eq!(lines[7], "Output written on thesis/main.pdf.");

    let slides = root.join("slides").to_string_lossy().into_owned();
    let (_, said) = made(&root, "slides/main.typ", &search, &["--pages", "1"]);
    heard[3] = &slides;
    heard.extend(["--pages", "1"]);
    let lines: Vec<_> = said.iter().filter(|line| !line.starts_with("E ")).collect();
    assert_eq!(lines[..9], heard);

    // What the reader says of either stands.
    let own = ["--root", "/", "--font-path", "x"];
    let (_, said) = made(&root, "thesis/main.typ", &search, &own);
    let lines: Vec<_> = said.iter().filter(|line| !line.starts_with("E ")).collect();
    assert_eq!(
        lines[1..7],
        ["compile", "main.typ", "--root", "/", "--font-path", "x"]
    );
}
