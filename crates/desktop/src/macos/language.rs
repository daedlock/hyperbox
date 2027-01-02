//! The language of the Mac. An app that starts from Finder or the Dock has no `LANG`, so the
//! person's list in System Settings › General › Language & Region is read (`AppleLanguages`).

use objc2_foundation::{NSUserDefaults, ns_string};

/// The person's first language, such as "nl-NL".
pub fn preferred() -> Option<String> {
    let languages =
        NSUserDefaults::standardUserDefaults().stringArrayForKey(ns_string!("AppleLanguages"))?;
    languages.firstObject().map(|first| first.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_mac_names_its_language() {
        let language = super::preferred().expect("every Mac has a first language");
        let code = language.split('-').next().unwrap();
        assert!(
            (2..=3).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_lowercase()),
            "a language code: {language}"
        );
    }
}
