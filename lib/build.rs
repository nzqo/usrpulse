extern crate pkg_config;

fn main() {
    println!("cargo:rerun-if-changed=src/c-lib");

    // Link against uhd and its boost dependency
    println!("cargo:rustc-link-search=/opt/homebrew/lib/");
    println!("cargo:rustc-link-search=/usr/lib/x86_64-linux-gnu/");
    println!("cargo:rustc-link-lib=uhd");
    println!("cargo:rustc-link-lib=boost_system");

    // Find uhd to include required library headers
    let uhd_lib = pkg_config::probe_library("uhd").unwrap();

    // build
    cxx_build::bridge("src/binding.rs")
        .file("wrapper/src/usrp.cpp")
        .flag_if_supported("-std=c++17")
        .includes(uhd_lib.include_paths)
        .compile("wrapper.a");
}
