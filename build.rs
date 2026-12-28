fn main() {
    let lib = pkg_config::probe_library("libpulse-mainloop-glib").unwrap();
    pkg_config::probe_library("libpulse").unwrap();
    cc::Build::new()
        .flag_if_supported("-Wno-unused-parameter")
        .includes(lib.include_paths)
        .file("src/pulse.c")
        .compile("bridge");
    println!("cargo:rerun-if-changed=src/pulse.c");
}
