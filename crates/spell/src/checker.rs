use std::collections::{HashMap, HashSet};

use crate::Error;
use crate::words::words;

/// A misspelled word in a text, in UTF-16 code units.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Miss {
    pub start: usize,
    pub end: usize,
    pub word: String,
}

/// One language's dictionary, with the person's own words, and the results of the paragraphs
/// it checked last: a draft is checked again after each pause in typing, and only the paragraphs
/// that changed since are checked word by word.
pub struct Checker {
    dictionary: spellbook::Dictionary,
    paragraphs: HashMap<String, Vec<Miss>>,
}

/// Hunspell dictionaries spell the apostrophe as ASCII; a draft often has the typographic one.
fn normalized(word: &str) -> std::borrow::Cow<'_, str> {
    if word.contains('\u{2019}') {
        word.replace('\u{2019}', "'").into()
    } else {
        word.into()
    }
}

fn is_paragraph_break(c: char) -> bool {
    c == '\n' || c == '\u{2029}'
}

impl Checker {
    /// A checker from the text of a Hunspell `.aff` and `.dic` file.
    pub fn new(aff: &str, dic: &str) -> Result<Self, Error> {
        let dictionary = spellbook::Dictionary::new(aff, dic)
            .map_err(|e| Error(format!("the dictionary does not parse: {e}")))?;
        Ok(Self {
            dictionary,
            paragraphs: HashMap::new(),
        })
    }

    /// Takes `word` as correct from now on (the person's word list).
    pub fn add_word(&mut self, word: &str) {
        let word = word.trim();
        // A '/' starts Hunspell flags; such a word is never one a draft shows as misspelled.
        if word.is_empty() || word.contains('/') {
            return;
        }
        if let Err(e) = self.dictionary.add(&normalized(word)) {
            log::warn!("Spelling: a word of the word list was not added: {e}");
        }
        self.paragraphs.clear();
    }

    pub fn is_correct(&self, word: &str) -> bool {
        self.dictionary.check(&normalized(word))
    }

    /// The misspelled words of `text`, except the words in `ignored`.
    pub fn misspelled(&mut self, text: &str, ignored: &HashSet<String>) -> Vec<Miss> {
        let mut checked = HashMap::with_capacity(self.paragraphs.len());
        let mut out = Vec::new();
        let mut base16 = 0;
        for paragraph in text.split(is_paragraph_break) {
            let misses = match self.paragraphs.remove(paragraph) {
                Some(misses) => misses,
                None => checked.get(paragraph).cloned().unwrap_or_else(|| {
                    words(paragraph)
                        .into_iter()
                        .filter(|w| !self.is_correct(w.text))
                        .map(|w| Miss {
                            start: w.start,
                            end: w.end,
                            word: w.text.to_owned(),
                        })
                        .collect()
                }),
            };
            out.extend(
                misses
                    .iter()
                    .filter(|m| !ignored.contains(&m.word))
                    .map(|m| Miss {
                        start: base16 + m.start,
                        end: base16 + m.end,
                        word: m.word.clone(),
                    }),
            );
            base16 += paragraph.encode_utf16().count() + 1;
            checked.insert(paragraph.to_owned(), misses);
        }
        // Only this text's paragraphs stay: the memory follows the draft, not its history.
        self.paragraphs = checked;
        out
    }

    /// At most `max` corrections for `word`, the likeliest first.
    pub fn suggest(&self, word: &str, max: usize) -> Vec<String> {
        let mut out = Vec::new();
        self.dictionary.suggest(&normalized(word), &mut out);
        out.truncate(max);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn english() -> Checker {
        crate::dictionaries::bundled()
            .load()
            .expect("the bundled dictionary loads")
    }

    fn found(misses: &[Miss]) -> Vec<(&str, usize, usize)> {
        misses
            .iter()
            .map(|m| (m.word.as_str(), m.start, m.end))
            .collect()
    }

    #[test]
    fn finds_the_misspelled_words_with_their_places() {
        let mut checker = english();
        let text = "Thanks for teh update.\u{2029}I recieved it, it’s fine.";
        let misses = checker.misspelled(text, &HashSet::new());
        assert_eq!(found(&misses), [("teh", 11, 14), ("recieved", 25, 33)]);
    }

    #[test]
    fn correct_text_has_no_misses() {
        let mut checker = english();
        let text = "Hello Lina, I'm sending the report tomorrow. It's in the shared folder, \
                    see https://example.com/report. Don't worry about the PDF.";
        assert_eq!(checker.misspelled(text, &HashSet::new()), []);
    }

    #[test]
    fn ignored_and_added_words_are_not_misses() {
        let mut checker = english();
        let text = "Hyperbox is teh app";
        let ignored = HashSet::from(["teh".to_owned()]);
        assert_eq!(
            found(&checker.misspelled(text, &ignored)),
            [("Hyperbox", 0, 8)]
        );
        checker.add_word("Hyperbox");
        assert_eq!(checker.misspelled(text, &ignored), []);
        assert!(checker.is_correct("Hyperbox"));
    }

    #[test]
    fn a_changed_paragraph_is_checked_again_and_the_others_keep_their_place() {
        let mut checker = english();
        let none = HashSet::new();
        checker.misspelled("first paragrph\nsecond", &none);
        // The first paragraph grows: the second's misses move with it.
        let misses = checker.misspelled("first paragrph here\nsecnd", &none);
        assert_eq!(found(&misses), [("paragrph", 6, 14), ("secnd", 20, 25)]);
        // The results of this text's paragraphs are kept, and only those.
        assert_eq!(checker.paragraphs.len(), 2);
        assert_eq!(
            checker.paragraphs["first paragrph here"][0].word,
            "paragrph"
        );
        // The same paragraph twice gives two sets of places.
        let misses = checker.misspelled("teh\nteh", &none);
        assert_eq!(found(&misses), [("teh", 0, 3), ("teh", 4, 7)]);
    }

    #[test]
    fn suggests_corrections() {
        let checker = english();
        let suggestions = checker.suggest("recieved", 5);
        assert!(suggestions.len() <= 5);
        assert_eq!(suggestions.first().map(String::as_str), Some("received"));
    }

    /// Checking a draft of 5,000 words: the time per 1,000 words, printed (run with
    /// `--nocapture`). Each word is new to the checker, as in a draft that was just opened.
    #[test]
    fn checks_five_thousand_words() {
        let started = std::time::Instant::now();
        let mut checker = english();
        eprintln!(
            "spell: en_US loads in {:.0} ms",
            started.elapsed().as_secs_f64() * 1e3
        );
        let sentence = "Thanks for the update about the quarterly report, I recieved it yesterday \
                        and will send my notes by Friday afternoon if that works for teh team.";
        let per = sentence.split_whitespace().count();
        let paragraphs: Vec<String> = (0..5000 / per + 1)
            .map(|i| format!("{sentence} Paragraph {i}."))
            .collect();
        let text = paragraphs.join("\u{2029}");
        let count = crate::words::words(&text).len();
        let started = std::time::Instant::now();
        let misses = checker.misspelled(&text, &HashSet::new());
        let first = started.elapsed();
        let started = std::time::Instant::now();
        checker.misspelled(&text, &HashSet::new());
        let again = started.elapsed();
        eprintln!(
            "spell: {count} words, first check {:.2} ms ({:.2} ms per 1,000 words), \
             again with no change {:.2} ms",
            first.as_secs_f64() * 1e3,
            first.as_secs_f64() * 1e6 / count as f64,
            again.as_secs_f64() * 1e3,
        );
        assert!(count >= 4000);
        assert_eq!(misses.len(), 2 * paragraphs.len());
    }
}
