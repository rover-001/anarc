#[path = "src/shield/bundled.rs"]
mod bundled_filters;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/anarc.ico");
    println!("cargo:rerun-if-changed=assets/anarc.rc");
    println!("cargo:rerun-if-changed=src/shield/bundled.rs");
    println!("cargo:rerun-if-changed=assets/filters");

    let out_dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    let engine = adblock::Engine::new_with_filter_set(bundled_filters::filter_set());
    std::fs::write(out_dir.join("bundled-filters.dat"), engine.serialize())
        .expect("write compiled shield filters");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" {
        // GPUI deeply nested view trees and debug call stacks overflow the default 1MB Windows stack.
        // Increase stack reserve to 16MB (matching Linux capability and Zed GPUI requirements).
        if target_env == "msvc" {
            println!("cargo:rustc-link-arg=/STACK:16777216");
        } else {
            println!("cargo:rustc-link-arg=-Wl,--stack,16777216");
        }

        // Do not gate this on the host OS: release binaries are cross-built on
        // Linux for the MSVC target, and the icon/version resource must still
        // be embedded. embed-resource uses llvm-rc for MSVC targets.
        if let Err(e) =
            embed_resource::compile("assets/anarc.rc", embed_resource::NONE).manifest_optional()
        {
            eprintln!("cargo:warning=Failed to compile Windows resource: {e}");
        }
    }
}
