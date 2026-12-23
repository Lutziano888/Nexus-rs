//! The main thread runs the page's JavaScript realm; Boa needs more than the 1 MB Windows gives a program's first
//! thread (a debug build needs about 1.5 MB for the engine's own setup). Reserve 64 MB: it costs no memory until
//! used.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // `NEXUS_VERSION=1.2.3` makes a build to be released under that version (see .github/workflows/release.yml).
    println!("cargo:rerun-if-env-changed=NEXUS_VERSION");
    println!("cargo:rustc-check-cfg=cfg(released)");
    if std::env::var_os("NEXUS_VERSION").is_some() {
        println!("cargo:rustc-cfg=released");
    }
    let on_msvc = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if on_msvc {
        println!("cargo:rustc-link-arg=/STACK:67108864");
    }
}
