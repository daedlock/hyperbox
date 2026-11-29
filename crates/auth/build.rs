//! The OAuth clients a build carries (see `config.rs`). Each value comes from the build
//! environment (the release workflow), else from the project's `.env` (gitignored; a developer's
//! one file for every local key, copied to each build slot). A build without them has none, and
//! sign-in reads the environment or a client file at run time.

use std::path::Path;

const VARS: [&str; 3] = [
    "HYPERBOX_GOOGLE_CLIENT_ID",
    "HYPERBOX_GOOGLE_CLIENT_SECRET",
    "HYPERBOX_MICROSOFT_CLIENT_ID",
];

fn main() {
    let dir = std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo manifest directory");
    let file = Path::new(&dir).join("../../.env");
    // A missing watched file counts as changed and would rerun this script on every build.
    if file.exists() {
        println!("cargo::rerun-if-changed={}", file.display());
    }
    let dotenv: Vec<(String, String)> = if file.exists() {
        // Dotenv errors may quote the line. Never print values from this file.
        dotenvy::from_path_iter(&file)
            .unwrap_or_else(|_| panic!("cannot read project .env"))
            .map(|entry| entry.unwrap_or_else(|_| panic!("invalid entry in project .env")))
            .collect()
    } else {
        Vec::new()
    };
    let mut pairs = String::new();
    for name in VARS {
        println!("cargo::rerun-if-env-changed={name}");
        let value = std::env::var(name)
            .ok()
            .or_else(|| {
                dotenv
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.clone())
            })
            .unwrap_or_default();
        let value = value.trim();
        if !value.is_empty() {
            // `{:?}` writes a Rust string literal; the build log never shows the value.
            pairs.push_str(&format!("({name:?}, {value:?}),\n"));
        }
    }
    let out =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo output directory"));
    std::fs::write(out.join("built_in_clients.rs"), format!("&[\n{pairs}]\n"))
        .expect("write the built-in OAuth clients");
}
