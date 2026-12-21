//! Hyperbox mail core. This crate has no Qt dependency: the app crate bridges it to QML.

pub mod archive;
pub mod contract;
pub mod debug_fetch;
pub mod demo;
pub mod folder_names;
pub mod gmail_search;
pub mod ipc;
pub mod mail;
pub mod private_fs;
pub mod profile;

/// The product's web domain, set at build time (`HYPERBOX_DOMAIN` in `.cargo/config.toml` or
/// the environment): the site, and booking links at `book.<domain>`.
pub const DOMAIN: &str = env!("HYPERBOX_DOMAIN");

/// The Hyperbox version: the one the app binary set (`set_version`; the release build compiles
/// it into `main.rs` from `HYPERBOX_VERSION`), else the workspace manifest's placeholder, which a
/// build by hand, a test and a tool binary report.
pub fn version() -> &'static str {
    VERSION.get().copied().unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// Sets the version this process reports. The app binary calls it before anything else; a
/// later call changes nothing.
pub fn set_version(version: &'static str) {
    let _ = VERSION.set(version);
}

static VERSION: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
