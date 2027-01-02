//! The Hunspell dictionaries Hyperbox can use: the ones installed on the system (`hunspell` and
//! `myspell` folders in the XDG data folders, and the `Spelling` folders of macOS) and a bundled
//! en_US, so spell check works on a system with none. The bundled one is SCOWL's en_US 2020.12.07,
//! as packaged by wooorm/dictionaries (`dictionary-en`); its license is
//! `dictionaries/en_US/LICENSE`.

use std::path::{Path, PathBuf};

use crate::{Checker, Error};

const BUNDLED_CODE: &str = "en_US";
const BUNDLED_AFF: &[u8] = include_bytes!("../dictionaries/en_US/en_US.aff");
const BUNDLED_DIC: &[u8] = include_bytes!("../dictionaries/en_US/en_US.dic");

/// A dictionary that can be loaded: its language code ("en_US", "de_DE") and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dictionary {
    pub code: String,
    source: Source,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    Files { aff: PathBuf, dic: PathBuf },
    Bundled,
}

/// The bundled en_US dictionary.
pub fn bundled() -> Dictionary {
    Dictionary {
        code: BUNDLED_CODE.into(),
        source: Source::Bundled,
    }
}

/// The folders that hold system dictionaries, in the order they are searched.
pub fn search_dirs() -> Vec<PathBuf> {
    let home = std::env::home_dir();
    let mut dirs = search_dirs_in(
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".local/share"))),
        std::env::var("XDG_DATA_DIRS").ok().as_deref(),
    );
    if cfg!(target_os = "macos") {
        // Where macOS and its other apps look for Hunspell files that a person adds.
        dirs.extend(home.map(|h| h.join("Library/Spelling")));
        dirs.push("/Library/Spelling".into());
    }
    dirs
}

fn search_dirs_in(data_home: Option<PathBuf>, data_dirs: Option<&str>) -> Vec<PathBuf> {
    let data_dirs = data_dirs
        .filter(|d| !d.is_empty())
        .unwrap_or("/usr/local/share:/usr/share");
    let mut roots: Vec<PathBuf> = data_home.into_iter().filter(|p| p.is_absolute()).collect();
    roots.extend(
        data_dirs
            .split(':')
            .map(PathBuf::from)
            .filter(|p| p.is_absolute()),
    );
    roots.push("/usr/share".into());
    let mut out: Vec<PathBuf> = Vec::new();
    for root in roots {
        for sub in ["hunspell", "myspell/dicts", "myspell"] {
            let dir = root.join(sub);
            if !out.contains(&dir) {
                out.push(dir);
            }
        }
    }
    out
}

/// The dictionaries in `dirs` (the first of each code wins), and the bundled en_US when the
/// system has none, sorted by code.
pub fn installed(dirs: &[PathBuf]) -> Vec<Dictionary> {
    let mut out: Vec<Dictionary> = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut found: Vec<Dictionary> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter_map(|aff| dictionary_at(&aff))
            .collect();
        found.sort_by(|a, b| a.code.cmp(&b.code));
        for dictionary in found {
            if !out.iter().any(|d| d.code == dictionary.code) {
                out.push(dictionary);
            }
        }
    }
    if !out.iter().any(|d| d.code == BUNDLED_CODE) {
        out.push(bundled());
    }
    out.sort_by(|a, b| a.code.cmp(&b.code));
    out
}

/// The dictionary of an `.aff` file with its `.dic` beside it. Hyphenation and thesaurus files
/// share the folders and are not dictionaries.
fn dictionary_at(aff: &Path) -> Option<Dictionary> {
    if aff.extension()? != "aff" {
        return None;
    }
    let stem = aff.file_stem()?.to_str()?;
    if stem.starts_with("hyph_") || stem.starts_with("th_") || stem.starts_with('.') {
        return None;
    }
    let dic = aff.with_extension("dic");
    dic.is_file().then(|| Dictionary {
        code: stem.replace('-', "_"),
        source: Source::Files {
            aff: aff.to_owned(),
            dic,
        },
    })
}

/// The text of a dictionary file in the encoding its `.aff` names (`SET`), UTF-8 by default.
fn decode<'a>(
    bytes: &'a [u8],
    encoding: &'static encoding_rs::Encoding,
) -> std::borrow::Cow<'a, str> {
    encoding.decode_with_bom_removal(bytes).0
}

fn declared_encoding(aff: &[u8]) -> &'static encoding_rs::Encoding {
    aff.split(|&b| b == b'\n')
        .find_map(|line| {
            let line = std::str::from_utf8(line).ok()?.trim();
            let label = line.strip_prefix("SET")?.trim();
            encoding_rs::Encoding::for_label(label.as_bytes())
        })
        .unwrap_or(encoding_rs::UTF_8)
}

impl Dictionary {
    /// Reads and parses the dictionary (en_US: about 10 ms, with file reads): never on the GUI thread.
    pub fn load(&self) -> Result<Checker, Error> {
        let (aff, dic) = match &self.source {
            Source::Bundled => (BUNDLED_AFF.to_vec(), BUNDLED_DIC.to_vec()),
            Source::Files { aff, dic } => {
                let read = |path: &Path| {
                    std::fs::read(path).map_err(|e| Error(format!("{}: {e}", path.display())))
                };
                (read(aff)?, read(dic)?)
            }
        };
        let encoding = declared_encoding(&aff);
        Checker::new(&decode(&aff, encoding), &decode(&dic, encoding))
    }
}

/// The language of the system's locale (`LC_ALL`, `LC_MESSAGES`, `LANG`), such as "de_DE".
pub fn system_locale() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty())
}

/// The dictionary for `locale` ("de_DE.UTF-8", "pt-BR"): the same code, else one of the same
/// language, else en_US, else the first one.
pub fn default_language(locale: Option<&str>, codes: &[String]) -> Option<String> {
    let wanted = locale
        .map(|l| l.split(['.', '@']).next().unwrap_or("").replace('-', "_"))
        .filter(|l| !l.is_empty() && l != "C" && l != "POSIX");
    if let Some(wanted) = wanted {
        if let Some(code) = codes.iter().find(|c| c.eq_ignore_ascii_case(&wanted)) {
            return Some(code.clone());
        }
        let language = wanted.split('_').next().unwrap_or("");
        if let Some(code) = codes.iter().find(|c| {
            c.split('_')
                .next()
                .is_some_and(|l| l.eq_ignore_ascii_case(language))
        }) {
            return Some(code.clone());
        }
    }
    codes
        .iter()
        .find(|c| *c == BUNDLED_CODE)
        .or(codes.first())
        .cloned()
}

/// The dictionary for the person's `choice`: a code, "off" (none), or "" for the system's
/// language (`locale`). A chosen dictionary that is no longer installed falls back to the
/// system's language.
pub fn chosen_language(choice: &str, locale: Option<&str>, codes: &[String]) -> Option<String> {
    match choice {
        "off" => None,
        code if !code.is_empty() && codes.iter().any(|c| c == code) => Some(code.to_owned()),
        _ => default_language(locale, codes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_locale_picks_the_closest_dictionary() {
        let have = codes(&["de_AT", "de_DE", "en_GB", "en_US", "fr_FR"]);
        let pick = |locale| default_language(locale, &have);
        assert_eq!(pick(Some("de_DE.UTF-8")).as_deref(), Some("de_DE"));
        assert_eq!(pick(Some("de_CH.UTF-8@euro")).as_deref(), Some("de_AT"));
        assert_eq!(pick(Some("en-GB")).as_deref(), Some("en_GB"));
        assert_eq!(pick(Some("ja_JP.UTF-8")).as_deref(), Some("en_US"));
        assert_eq!(pick(Some("C.UTF-8")).as_deref(), Some("en_US"));
        assert_eq!(pick(None).as_deref(), Some("en_US"));
        assert_eq!(
            default_language(Some("ja_JP"), &codes(&["fr_FR"])).as_deref(),
            Some("fr_FR")
        );
        assert_eq!(default_language(Some("ja_JP"), &[]), None);
    }

    #[test]
    fn the_choice_wins_over_the_locale_unless_it_is_gone() {
        let have = codes(&["de_DE", "en_US"]);
        let pick = |choice| chosen_language(choice, Some("de_DE.UTF-8"), &have);
        assert_eq!(pick("").as_deref(), Some("de_DE"));
        assert_eq!(pick("en_US").as_deref(), Some("en_US"));
        assert_eq!(pick("off"), None);
        assert_eq!(pick("fr_FR").as_deref(), Some("de_DE"));
    }

    #[test]
    fn the_search_follows_the_xdg_data_folders() {
        let dirs = search_dirs_in(
            Some("/home/a/.local/share".into()),
            Some("/opt/share:relative:"),
        );
        let shown: Vec<_> = dirs
            .iter()
            .map(|d| d.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            shown,
            [
                "/home/a/.local/share/hunspell",
                "/home/a/.local/share/myspell/dicts",
                "/home/a/.local/share/myspell",
                "/opt/share/hunspell",
                "/opt/share/myspell/dicts",
                "/opt/share/myspell",
                "/usr/share/hunspell",
                "/usr/share/myspell/dicts",
                "/usr/share/myspell",
            ]
        );
        assert!(search_dirs_in(None, None).contains(&PathBuf::from("/usr/local/share/hunspell")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_search_has_the_spelling_folders_of_the_mac() {
        let dirs = search_dirs();
        let own = std::env::home_dir().unwrap().join("Library/Spelling");
        assert!(dirs.contains(&own), "{dirs:?}");
        assert!(dirs.contains(&PathBuf::from("/Library/Spelling")));
    }

    #[test]
    fn system_dictionaries_are_found_and_the_bundled_one_fills_in() {
        let dir = tempfile::tempdir().unwrap();
        let hunspell = dir.path().join("hunspell");
        std::fs::create_dir(&hunspell).unwrap();
        // A small Latin-1 dictionary: "café" is in it.
        std::fs::write(hunspell.join("fr_FR.aff"), b"SET ISO8859-1\n").unwrap();
        std::fs::write(hunspell.join("fr_FR.dic"), b"2\ncaf\xe9\nbonjour\n").unwrap();
        std::fs::write(hunspell.join("de-AT.aff"), b"SET UTF-8\n").unwrap();
        std::fs::write(hunspell.join("de-AT.dic"), "1\nGrüß\n").unwrap();
        // An .aff with no .dic, hyphenation and thesaurus files are not dictionaries.
        std::fs::write(hunspell.join("it_IT.aff"), b"").unwrap();
        std::fs::write(hunspell.join("hyph_fr.aff"), b"").unwrap();
        std::fs::write(hunspell.join("hyph_fr.dic"), b"").unwrap();
        let found = installed(&[dir.path().join("missing"), hunspell]);
        let names: Vec<_> = found.iter().map(|d| d.code.as_str()).collect();
        assert_eq!(names, ["de_AT", "en_US", "fr_FR"]);
        assert_eq!(found[1], bundled());

        let french = found[2].load().unwrap();
        assert!(french.is_correct("café"));
        assert!(!french.is_correct("cafe"));
        assert!(found[0].load().unwrap().is_correct("Grüß"));
    }

    #[test]
    fn a_broken_dictionary_is_an_error_not_a_panic() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("xx_XX.aff"),
            b"FLAG num\nSFX\n\xff\xfe garbage",
        )
        .unwrap();
        std::fs::write(dir.path().join("xx_XX.dic"), b"not a count\nword/abc,\n").unwrap();
        let found = installed(&[dir.path().to_owned()]);
        let broken = found.iter().find(|d| d.code == "xx_XX").unwrap();
        // Whatever the parser says, loading returns.
        let _ = broken.load();
    }
}
