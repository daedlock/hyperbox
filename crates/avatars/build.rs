fn main() {
    println!("cargo:rustc-check-cfg=cfg(has_evolution_contacts)");
    println!("cargo:rerun-if-changed=src/contacts.c");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    let Ok(ebook) = pkg_config::probe_library("libebook-1.2") else {
        return;
    };
    cc::Build::new()
        .file("src/contacts.c")
        .includes(ebook.include_paths)
        .compile("hyperbox_desktop_contacts");
    println!("cargo:rustc-cfg=has_evolution_contacts");
}
