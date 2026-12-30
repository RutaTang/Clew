// clew patch: compiles the parser generated from the grammar and the scanner
// the grammar's authors wrote (vendor/README.md).
fn main() {
    let src_dir = std::path::Path::new("src");
    println!("cargo:rerun-if-changed=src/parser.c");
    println!("cargo:rerun-if-changed=src/scanner.c");
    let mut build = cc::Build::new();
    build
        .include(src_dir)
        .flag_if_supported("-Wno-unused-parameter")
        .flag_if_supported("-Wno-unused-but-set-variable")
        .flag_if_supported("-Wno-trigraphs")
        .opt_level(2);
    // Node names are UTF-8 in the queries; MSVC encodes a string literal in
    // the system's code page unless told otherwise (as for Lean's grammar).
    if build.get_compiler().is_like_msvc() {
        build.flag("/utf-8");
    }
    build
        .file(src_dir.join("parser.c"))
        .file(src_dir.join("scanner.c"))
        .compile("parser");
}
