fn main() {
    println!("cargo:rerun-if-changed=src/refused_calls.c");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        cc::Build::new()
            .file("src/refused_calls.c")
            .warnings_into_errors(true)
            // Nothing calls it by name, so it has to be linked as a whole.
            .link_lib_modifier("+whole-archive")
            .compile("refused_calls");
    }
}
