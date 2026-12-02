use std::io::Write;
use std::path::PathBuf;

/// The words the person added to the dictionary ("Add to dictionary"), one per line in a UTF-8
/// file. They count in every language.
pub struct PersonalWords {
    path: PathBuf,
}

impl PersonalWords {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// The words in the file; none when it does not exist or cannot be read.
    pub fn load(&self) -> Vec<String> {
        match std::fs::read(&self.path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes)
                .lines()
                .map(str::trim)
                .filter(|w| !w.is_empty())
                .map(str::to_owned)
                .collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                log::warn!("Spelling: the word list cannot be read: {e}");
                Vec::new()
            }
        }
    }

    /// Adds `word` at the end of the file (made with its folder when missing). A word that is
    /// already in the list, or that is not one word, is not written.
    pub fn add(&self, word: &str) -> std::io::Result<()> {
        let word = word.trim();
        if word.is_empty()
            || word.contains(char::is_whitespace)
            || self.load().iter().any(|w| w == word)
        {
            return Ok(());
        }
        if let Some(folder) = self.path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        // A list that a cut-off write left without its last line break still gets a line.
        let ends_open = std::fs::read(&self.path)
            .map(|b| b.last().is_some_and(|&c| c != b'\n'))
            .unwrap_or(false);
        let line = if ends_open {
            format!("\n{word}\n")
        } else {
            format!("{word}\n")
        };
        file.write_all(line.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_added_once_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let list = PersonalWords::new(dir.path().join("spelling").join("words.txt"));
        assert!(list.load().is_empty());
        list.add("Hyperbox").unwrap();
        list.add(" Hyperbox ").unwrap();
        list.add("Lina’s").unwrap();
        list.add("two words").unwrap();
        list.add("").unwrap();
        assert_eq!(list.load(), ["Hyperbox", "Lina’s"]);
    }

    #[test]
    fn a_list_cut_off_mid_line_keeps_both_words() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("words.txt");
        std::fs::write(&path, "first\nhalf").unwrap();
        let list = PersonalWords::new(path);
        list.add("next").unwrap();
        assert_eq!(list.load(), ["first", "half", "next"]);
    }
}
