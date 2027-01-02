//! HTML character references (`&eacute;`, `&#8217;`), as browsers read them.

use std::collections::HashMap;
use std::sync::LazyLock;

/// The names of the HTML standard that stand for one character, each with its code point. A name
/// is there twice when old pages may write it without the `;` (`copy;` and `copy`).
static NAMES: LazyLock<HashMap<&str, char>> = LazyLock::new(|| {
    include_str!("../data/entities.txt")
        .lines()
        .filter_map(|line| {
            let (name, code) = line.split_once(' ')?;
            let code = u32::from_str_radix(code, 16).ok()?;
            Some((name, char::from_u32(code)?))
        })
        .collect()
});

/// The characters of 128 to 159 in a numeric reference: HTML reads them as Windows-1252, as old
/// mail programs write them (`&#146;` is ’). The five gaps stay control characters.
const WINDOWS_1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// The character of the reference `body`: the text after the `&`, with its `;` when it has one
/// (`eacute;`, `#233;`, `#xe9`). `None` for an unknown name, and for a name that needs its `;`.
pub fn entity(body: &str) -> Option<char> {
    let Some(number) = body.strip_prefix('#') else {
        return NAMES.get(body).copied();
    };
    let number = number.strip_suffix(';').unwrap_or(number);
    let (digits, radix) = match number.strip_prefix(['x', 'X']) {
        Some(hex) => (hex, 16),
        None => (number, 10),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    // Zero, a surrogate or a number past Unicode is the replacement character.
    let code = u32::from_str_radix(digits, radix).unwrap_or(u32::MAX);
    Some(match code {
        0x80..=0x9f => WINDOWS_1252[(code - 0x80) as usize],
        _ => char::from_u32(code)
            .filter(|c| *c != '\0')
            .unwrap_or('\u{fffd}'),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_numbers_read_as_in_a_browser() {
        for (body, expected) in [
            ("eacute;", Some('é')),
            ("eacute", Some('é')),
            ("ccaron;", Some('č')),
            ("ccaron", None),
            ("Uuml;", Some('Ü')),
            ("nbsp;", Some('\u{a0}')),
            ("apos;", Some('\'')),
            ("bogus;", None),
            ("", None),
            (";", None),
            ("#233;", Some('é')),
            ("#xE9", Some('é')),
            ("#146;", Some('’')),
            ("#x80;", Some('€')),
            ("#159;", Some('Ÿ')),
            ("#0;", Some('\u{fffd}')),
            ("#xd800;", Some('\u{fffd}')),
            ("#99999999999;", Some('\u{fffd}')),
            ("#;", None),
            ("#x;", None),
            ("#+5;", None),
        ] {
            assert_eq!(entity(body), expected, "{body}");
        }
    }
}
