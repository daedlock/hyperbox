//! The desktop contacts (libebook from Evolution Data Server, `crates/avatars/src/contacts.c`)
//! open their address books with the system SQLite. If even part of the bundled SQLite API is
//! exported by the process, the dynamic loader can mix the two implementations. The version
//! script `private-sqlite.map` (`build.rs`) keeps the bundled copy local; this test checks it.
#![cfg(target_os = "linux")]

#[test]
fn the_app_keeps_bundled_sqlite_private() {
    let symbols = std::process::Command::new("nm")
        .args([
            "--dynamic",
            "--defined-only",
            env!("CARGO_BIN_EXE_hyperbox"),
        ])
        .output()
        .expect("binutils nm is installed");
    assert!(symbols.status.success());
    let output = String::from_utf8(symbols.stdout).unwrap();
    let leaked: Vec<_> = output
        .lines()
        .filter_map(|line| line.split_whitespace().last())
        .filter(|name| name.starts_with("sqlite3"))
        .collect();
    assert!(
        leaked.is_empty(),
        "SQLite symbols exported by Hyperbox: {leaked:?}"
    );
}
