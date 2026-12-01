//! The Hyperbox UI design tokens (`data/tokens.json`) as typed Rust data, and the
//! generators that turn them, and the bundle's icon set, into `Theme.qml` and `Icons.qml` for the
//! `Hyperbox.Ui` QML module.
//! No Qt dependency: the app also uses [`color`] at run time for the System theme.

pub mod audit;
pub mod calendar;
pub mod color;
pub mod icons;
pub mod import;
pub mod model;
pub mod qml;
pub mod shadow;
pub mod stock;
pub mod system;
pub mod theme;

use std::fmt;
use std::path::{Path, PathBuf};

pub use model::Tokens;

/// `data/tokens.json`: the tokens of the Hyperbox UI design system, copied from its artifact.
pub fn default_tokens_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("data/tokens.json")
}

/// `data/icons.js`: the icon tables of the Hyperbox UI bundle, copied from its artifact.
pub fn default_icons_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("data/icons.js")
}

/// The tokens built into this crate, for use at run time (the System theme).
pub fn bundled() -> Tokens {
    serde_json::from_str(include_str!("../data/tokens.json"))
        .expect("data/tokens.json is valid (tested)")
}

/// Reads and parses a tokens file.
pub fn load(path: &Path) -> Result<Tokens, Error> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| Error::new(format!("{}: {e}", path.display())))?;
    serde_json::from_str(&text).map_err(|e| Error::new(format!("{}: {e}", path.display())))
}

/// A token that cannot be read or converted.
#[derive(Debug, Clone, PartialEq)]
pub struct Error(String);

impl Error {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// Every generated file, as (path under `crates/ui/`, bytes): Theme.qml from the tokens, and
/// Icons.qml from the bundle's icon and brand tables.
pub fn outputs(tokens: &Tokens, bundle_js: &str) -> Result<Vec<(PathBuf, Vec<u8>)>, Error> {
    Ok(vec![
        (
            PathBuf::from("qml/foundation/Theme.qml"),
            qml::theme_qml(tokens)?.into_bytes(),
        ),
        (
            PathBuf::from("qml/foundation/Icons.qml"),
            icons::icons_qml(&icons::parse(bundle_js)?, &icons::parse_brands(bundle_js)?)
                .into_bytes(),
        ),
    ])
}

/// Loads the default sources and returns every generated file.
pub fn default_outputs() -> Result<Vec<(PathBuf, Vec<u8>)>, Error> {
    let tokens = load(&default_tokens_path())?;
    let icons_path = default_icons_path();
    let icons = std::fs::read_to_string(&icons_path)
        .map_err(|e| Error::new(format!("{}: {e}", icons_path.display())))?;
    outputs(&tokens, &icons)
}

/// `crates/ui`, where the generated files live.
pub fn ui_crate_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui")
}
