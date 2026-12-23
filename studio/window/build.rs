fn main() {
    // The rows share the engine tests' fresh project, which asks for this;
    // cargo sets it for integration tests only.
    println!(
        "cargo:rustc-env=CARGO_TARGET_TMPDIR={}/tmp",
        std::env::var("OUT_DIR").unwrap_or_default()
    );
    let c = slint_build::CompilerConfiguration::new()
        .with_style("fluent-dark".into())
        .with_debug_info(true);
    if let Err(e) = slint_build::compile_with_config("ui/studio.slint", c) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
