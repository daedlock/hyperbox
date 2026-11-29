//! Hyperbox mail core. This crate has no Qt dependency: the app crate bridges it to QML.

pub mod contract;
pub mod debug_fetch;
pub mod demo;
pub mod env;
pub mod gmail_search;
pub mod mail;
pub mod profile;

/// The product's web domain, set at build time (`HYPERBOX_DOMAIN` in `.cargo/config.toml` or
/// the environment): the site, and booking links at `book.<domain>`.
pub const DOMAIN: &str = env!("HYPERBOX_DOMAIN");

/// The Hyperbox version, from the workspace manifest.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
