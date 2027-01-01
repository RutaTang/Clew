// clew patch: the release's build script passed `-Wno-unused-parameter`
// unconditionally, which MSVC's cl.exe rejects (error D8021: invalid numeric
// argument '/Wno-unused-parameter'), so the grammar could not be built for
// Windows at all. Asking cc for the flag only where the compiler takes it —
// as the other tree-sitter grammars do — and compiling as UTF-8 under MSVC,
// as the vendored tree-sitter-yaml and tree-sitter-less do, so that a node
// named with a non-ASCII letter is spelled as the queries spell it on
// Windows too. The target's environment is read from Cargo's variable, not
// `cfg!`: a build script is compiled for the host, so `cfg!(target_env)`
// would answer for the machine running the build when cross-compiling.
fn main() {
    let src_dir = std::path::Path::new("src");

    let mut c_config = cc::Build::new();
    c_config.flag_if_supported("-Wno-unused-parameter");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        c_config.flag("-utf-8");
    }
    c_config.std("c11").include(src_dir);

    for name in ["parser.c", "scanner.c"] {
        let path = src_dir.join(name);
        c_config.file(&path);
        println!("cargo:rerun-if-changed={}", path.to_str().unwrap());
    }

    c_config.compile("tree-sitter-scss");
}
