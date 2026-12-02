//! The words of a text that spell check looks at. It leaves out what a dictionary cannot judge:
//! web and mail addresses, file and domain names, words with digits, ALL-CAPS words (names of
//! things, acronyms), one-letter words, and quoted lines (`> ` at the start of a line).

/// A word to check: its text and where it is, in UTF-16 code units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Word<'a> {
    pub text: &'a str,
    pub start: usize,
    pub end: usize,
}

fn is_line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{2028}' | '\u{2029}' | '\u{000B}' | '\u{000C}'
    )
}

fn is_apostrophe(c: char) -> bool {
    c == '\'' || c == '\u{2019}'
}

/// A run of text between spaces that is an address or code, not words: a URL, a mail address,
/// a path, a domain or file name ("hyperbox.email", "notes.txt"), an identifier.
fn is_address(chunk: &str) -> bool {
    let trimmed = chunk.trim_matches(|c: char| !c.is_alphanumeric());
    if trimmed.contains("://") || trimmed.to_lowercase().starts_with("www.") {
        return true;
    }
    if trimmed.contains([
        '@', '/', '\\', '_', '=', '#', '&', '{', '}', '<', '>', '|', '~', '$', '%',
    ]) {
        return true;
    }
    let chars: Vec<char> = trimmed.chars().collect();
    chars
        .windows(3)
        .any(|w| w[1] == '.' && w[0].is_alphanumeric() && w[2].is_alphanumeric())
}

/// The words to check in `text`, in order.
pub fn words(text: &str) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    // (byte, UTF-16) at the start of the current run of non-space characters.
    let mut chunk: Option<(usize, usize)> = None;
    let mut line_start = true;
    let mut quoted = false;
    let mut at16 = 0;
    for (at, c) in text.char_indices() {
        if c.is_whitespace() {
            if let Some((byte, u16)) = chunk.take() {
                chunk_words(&text[byte..at], u16, &mut line_start, &mut quoted, &mut out);
            }
            if is_line_break(c) {
                line_start = true;
                quoted = false;
            }
        } else if chunk.is_none() {
            chunk = Some((at, at16));
        }
        at16 += c.len_utf16();
    }
    if let Some((byte, u16)) = chunk {
        chunk_words(&text[byte..], u16, &mut line_start, &mut quoted, &mut out);
    }
    out
}

fn chunk_words<'a>(
    chunk: &'a str,
    start16: usize,
    line_start: &mut bool,
    quoted: &mut bool,
    out: &mut Vec<Word<'a>>,
) {
    if std::mem::take(line_start) && chunk.starts_with('>') {
        *quoted = true;
    }
    if *quoted || is_address(chunk) {
        return;
    }
    let chars: Vec<(usize, char)> = chunk.char_indices().collect();
    let mut at16 = start16;
    let mut word: Option<(usize, usize)> = None;
    for (i, &(at, c)) in chars.iter().enumerate() {
        // An apostrophe inside a word ("don't", "it’s") belongs to it.
        let inside = c.is_alphanumeric()
            || (is_apostrophe(c)
                && word.is_some()
                && chars.get(i + 1).is_some_and(|&(_, n)| n.is_alphanumeric()));
        if inside {
            word.get_or_insert((at, at16));
        } else if let Some((byte, u16)) = word.take() {
            push(&chunk[byte..at], u16, out);
        }
        at16 += c.len_utf16();
    }
    if let Some((byte, u16)) = word {
        push(&chunk[byte..], u16, out);
    }
}

fn push<'a>(text: &'a str, start: usize, out: &mut Vec<Word<'a>>) {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let digits = text.chars().any(|c| c.is_numeric());
    let all_caps = text.chars().filter(|c| c.is_uppercase()).count() >= 2
        && !text.chars().any(char::is_lowercase);
    if letters < 2 || digits || all_caps {
        return;
    }
    out.push(Word {
        text,
        start,
        end: start + text.encode_utf16().count(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(text: &str) -> Vec<&str> {
        words(text).into_iter().map(|w| w.text).collect()
    }

    #[test]
    fn plain_words_and_their_utf16_places() {
        let found = words("Hello wörld, it’s 😀 fine.");
        let got: Vec<_> = found.iter().map(|w| (w.text, w.start, w.end)).collect();
        // The emoji is two UTF-16 units.
        assert_eq!(
            got,
            [
                ("Hello", 0, 5),
                ("wörld", 6, 11),
                ("it’s", 13, 17),
                ("fine", 21, 25)
            ]
        );
    }

    #[test]
    fn addresses_and_code_are_not_words() {
        let text = "See https://example.com/a?b=c and www.example.org, mail lina@example.com \
                    or open notes.txt in C:\\temp, my_var too.";
        assert_eq!(
            texts(text),
            ["See", "and", "mail", "or", "open", "in", "too"]
        );
    }

    #[test]
    fn digits_caps_and_single_letters_are_skipped() {
        assert_eq!(
            texts("Meet at 10am, call ASAP about the IMAP2 x thing."),
            ["Meet", "at", "call", "about", "the", "thing"]
        );
        // A capital first letter is a word to check.
        assert_eq!(texts("Teh Gmail"), ["Teh", "Gmail"]);
    }

    #[test]
    fn quoted_lines_are_skipped() {
        let text = "Thanks!\n> Can yuo send it?\n>> old tetx\nSure thing";
        assert_eq!(texts(text), ["Thanks", "Sure", "thing"]);
        // A quote mark later in the line is not a quote.
        assert_eq!(texts("a -> b is fine"), ["is", "fine"]);
        // The paragraph separator of a rich text editor ends a line too.
        assert_eq!(texts("> quoted\u{2029}free"), ["free"]);
    }

    #[test]
    fn hyphens_and_outer_quotes_split_words() {
        assert_eq!(
            texts("a well-known 'word' and rock'n'roll"),
            ["well", "known", "word", "and", "rock'n'roll"]
        );
    }

    #[test]
    fn untrusted_text_never_panics() {
        // Every char boundary of a mixed text, and odd control characters.
        let text = "é😀a'\u{2029}>x@y.z ’b\u{0301}c \u{200d} \r\n\t'' ";
        for (at, _) in text.char_indices() {
            let _ = words(&text[at..]);
            let _ = words(&text[..at]);
        }
        let all: String = (0u32..0x3000).filter_map(char::from_u32).collect();
        for w in words(&all) {
            assert!(w.start < w.end);
        }
    }
}
