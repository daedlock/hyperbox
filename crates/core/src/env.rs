//! Environment switches: each one is `HYPERBOX_<NAME>`. Hyperbox was named Hushbox until
//! 2026-11-28; until the release after that, the old `HUSHBOX_<NAME>` still works when the new
//! variable is not set, so a shell profile or a `.env` file of the old name keeps working.

use std::ffi::OsString;

/// The value of `name` (a `HYPERBOX_…` variable), else of its old `HUSHBOX_…` name.
pub fn var_os(name: &str) -> Option<OsString> {
    std::env::var_os(name).or_else(|| std::env::var_os(legacy_name(name)?))
}

/// [`var_os`] as text; a value that is not UTF-8 is `None`.
pub fn var(name: &str) -> Option<String> {
    var_os(name).and_then(|v| v.into_string().ok())
}

/// The old name of a `HYPERBOX_…` name: `HUSHBOX_…`. `None` for any other name.
pub fn legacy_name(name: &str) -> Option<String> {
    name.strip_prefix("HYPERBOX_")
        .map(|rest| format!("HUSHBOX_{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_name_is_the_same_name_with_the_old_prefix() {
        assert_eq!(
            legacy_name("HYPERBOX_DATA_DIR").as_deref(),
            Some("HUSHBOX_DATA_DIR")
        );
        assert_eq!(legacy_name("XDG_DATA_HOME"), None);
    }
}
