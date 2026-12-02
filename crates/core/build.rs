//! The build's profile ([`profile`](src/profile.rs)): `HYPERBOX_PROFILE` from the build
//! environment, else from the project's `.env` (gitignored, copied to each build slot), else
//! `Devel` in a debug build and the release app in a release build. `release` names the release
//! app in any build.

use std::path::Path;

const VAR: &str = "HYPERBOX_PROFILE";
const APP_ID: &str = "email.hyperbox.Hyperbox";

fn main() {
    let dir = std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo manifest directory");
    let file = Path::new(&dir).join("../../.env");
    // A missing watched file counts as changed and would rerun this script on every build.
    if file.exists() {
        println!("cargo::rerun-if-changed={}", file.display());
    }
    println!("cargo::rerun-if-env-changed={VAR}");
    let chosen = std::env::var(VAR).ok().or_else(|| {
        if !file.exists() {
            return None;
        }
        // Dotenv errors may quote the line. Never print values from this file.
        dotenvy::from_path_iter(&file)
            .unwrap_or_else(|_| panic!("cannot read project .env"))
            .map(|entry| entry.unwrap_or_else(|_| panic!("invalid entry in project .env")))
            .find(|(key, _)| key == VAR)
            .map(|(_, value)| value)
    });
    let debug = std::env::var_os("CARGO_CFG_DEBUG_ASSERTIONS").is_some();
    let name = match chosen.as_deref().map(str::trim) {
        Some("release") => String::new(),
        Some("") | None if debug => "Devel".to_owned(),
        Some("") | None => String::new(),
        Some(name) => name.to_owned(),
    };
    // The name is one element of a D-Bus name and part of folder names.
    assert!(
        name.is_empty()
            || name.starts_with(|c: char| c.is_ascii_alphabetic())
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
        "{VAR} must be `release`, or a letter followed by letters, digits or _"
    );
    let (app_id, folder, slug) = if name.is_empty() {
        (
            APP_ID.to_owned(),
            "Hyperbox".to_owned(),
            "hyperbox".to_owned(),
        )
    } else {
        (
            format!("{APP_ID}.{name}"),
            format!("Hyperbox-{name}"),
            format!("hyperbox-{}", name.to_lowercase()),
        )
    };
    let app_path = format!("/{}", app_id.replace('.', "/"));
    println!("cargo::rustc-env=HYPERBOX_PROFILE_NAME={name}");
    println!("cargo::rustc-env=HYPERBOX_APP_ID={app_id}");
    println!("cargo::rustc-env=HYPERBOX_APP_PATH={app_path}");
    println!("cargo::rustc-env=HYPERBOX_FOLDER={folder}");
    println!("cargo::rustc-env=HYPERBOX_SLUG={slug}");
    // A URI scheme has no `_`.
    println!(
        "cargo::rustc-env=HYPERBOX_URL_SCHEME={}",
        slug.replace('_', "-")
    );
}
