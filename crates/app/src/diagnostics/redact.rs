//! Removes personal data and secrets from a line before it goes to a log or a crash report.
//! An error's text can hold whatever a server or a library put in it, so every line goes
//! through [`redact`], not only the ones a caller thinks are risky.

/// `text` without mail addresses, URL paths and queries, secrets after a key ("password=",
/// `"access_token":`, "Bearer"), long opaque ids (server ids, tokens) and the home folder.
pub fn redact(text: &str) -> String {
    let text = home(text);
    let text = urls(&text);
    let text = addresses(&text);
    let text = keyed_secrets(&text);
    long_ids(&text)
}

/// Keys whose value is a secret. Matched without case, as a whole word.
const SECRET_KEYS: &[&str] = &[
    "access_token",
    "refresh_token",
    "id_token",
    "client_secret",
    "password",
    "passwd",
    "secret",
    "token",
];

/// Schemes before a credential, followed by a space.
const AUTH_SCHEMES: &[&str] = &["bearer", "basic"];

/// An opaque id or token is at least this long.
const LONG_ID: usize = 32;

fn home(text: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) if home.len() > 1 => text.replace(home.trim_end_matches('/'), "~"),
        _ => text.to_owned(),
    }
}

/// Where a URL or a value ends.
fn ends_value(c: char) -> bool {
    c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`' | ')' | ']' | '}' | ',')
}

/// `scheme://user@host/path?query` becomes `scheme://host/<redacted>`: the host says which
/// server failed; the user, path and query can hold an address, an id or a token.
fn urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let scheme_start = rest[..at]
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
            .map_or(0, |i| i + 1);
        if scheme_start == at {
            out.push_str(&rest[..at + 3]);
            rest = &rest[at + 3..];
            continue;
        }
        out.push_str(&rest[..at + 3]);
        let after = &rest[at + 3..];
        let end = after.find(ends_value).unwrap_or(after.len());
        let url = &after[..end];
        let authority_end = url.find(['/', '?', '#']).unwrap_or(url.len());
        let authority = &url[..authority_end];
        out.push_str(authority.rsplit('@').next().unwrap_or(authority));
        // A bare `/` stays: it is what an earlier pass left before `<redacted>`.
        match &url[authority_end..] {
            "" => {}
            "/" => out.push('/'),
            _ => out.push_str("/<redacted>"),
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

fn is_local_part(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-' | '\'')
}

fn is_domain_part(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '-')
}

/// `name@example.com` becomes `<address>`.
fn addresses(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for (at, _) in text.match_indices('@') {
        if at < copied {
            continue;
        }
        let start = text[copied..at]
            .rfind(|c: char| !is_local_part(c))
            .map_or(copied, |i| {
                copied + i + text[copied + i..].chars().next().map_or(1, char::len_utf8)
            });
        let domain = &text[at + 1..];
        let domain_len = domain
            .find(|c: char| !is_domain_part(c))
            .unwrap_or(domain.len());
        let domain = domain[..domain_len].trim_end_matches(['.', '-']);
        let is_address = start < at
            && domain
                .rsplit_once('.')
                .is_some_and(|(name, top)| !name.is_empty() && top.len() >= 2);
        if is_address {
            out.push_str(&text[copied..start]);
            out.push_str("<address>");
            copied = at + 1 + domain.len();
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// The value after a secret key or an auth scheme becomes `<redacted>`.
fn keyed_secrets(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut i = 0;
    while i < text.len() {
        let word_start = i == 0 || !is_word(text[..i].chars().next_back().unwrap_or(' '));
        let value_at = word_start
            .then(|| secret_value_start(text, &lower, i))
            .flatten();
        let value_end = value_at.map(|value| {
            let len = text[value..].find(|c: char| ends_value(c) || c == '&' || c == ';');
            (value, value + len.unwrap_or(text.len() - value))
        });
        // An empty value (an earlier `<redacted>`) stays.
        match value_end.filter(|(value, end)| end > value) {
            Some((value, end)) => {
                out.push_str(&text[copied..value]);
                out.push_str("<redacted>");
                copied = end;
                i = end.max(i + 1);
            }
            None => i += text[i..].chars().next().map_or(1, char::len_utf8),
        }
        while !text.is_char_boundary(i) {
            i += 1;
        }
    }
    out.push_str(&text[copied.min(text.len())..]);
    out
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Where the secret starts when a key or a scheme starts at `i`.
fn secret_value_start(text: &str, lower: &str, i: usize) -> Option<usize> {
    for scheme in AUTH_SCHEMES {
        if lower[i..].starts_with(scheme) && text[i + scheme.len()..].starts_with(' ') {
            let value = i + scheme.len() + 1;
            return (value < text.len()).then_some(value);
        }
    }
    for key in SECRET_KEYS {
        if !lower[i..].starts_with(key) {
            continue;
        }
        let after = &text[i + key.len()..];
        if after.starts_with(is_word) {
            continue;
        }
        // `key=v`, `"key":"v"`, `"key": "v"`; `key: v` only for a compound key, as an error
        // text says "the token: invalid_grant".
        let quote = usize::from(after.starts_with('"'));
        let gap = after[quote..].len() - after[quote..].trim_start().len();
        let sep = &after[quote + gap..];
        let colon = sep.starts_with(':') && (quote == 1 || key.contains('_'));
        if !(sep.starts_with('=') || colon) {
            continue;
        }
        let value = &sep[1..];
        let skip = value.len() - value.trim_start_matches([' ', '"', '\'']).len();
        let start = text.len() - value.len() + skip;
        return (start < text.len()).then_some(start);
    }
    None
}

fn is_id_part(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '=' | '_' | '-')
}

/// A run of at least [`LONG_ID`] id characters with a letter and a digit (a server's message id,
/// a token, a UUID) becomes `<id>`. Words and paths have no such run.
fn long_ids(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run_start = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        if i < text.len() && is_id_part(c) {
            run_start.get_or_insert(i);
            continue;
        }
        if let Some(start) = run_start.take() {
            let run = &text[start..i];
            let opaque = run.len() >= LONG_ID
                && run.contains(|c: char| c.is_ascii_digit())
                && run.contains(|c: char| c.is_ascii_alphabetic());
            out.push_str(if opaque { "<id>" } else { run });
        }
        if i < text.len() {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_removed() {
        assert_eq!(
            redact("ana.lopez+news@mail.example.com cannot sign in"),
            "<address> cannot sign in"
        );
        assert_eq!(
            redact("from <o'brien@example.org>, to bob@example.co.uk."),
            "from <<address>>, to <address>."
        );
    }

    #[test]
    fn urls_keep_only_the_scheme_and_host() {
        assert_eq!(
            redact("GET https://oauth2.example.com/token?code=4/abc&state=x failed"),
            "GET https://oauth2.example.com/<redacted> failed"
        );
        assert_eq!(
            redact("imaps://ana@example.com:993 refused"),
            "imaps://example.com:993 refused"
        );
        assert_eq!(redact("(https://example.com)"), "(https://example.com)");
    }

    #[test]
    fn secrets_after_a_key_are_removed() {
        assert_eq!(
            redact(r#"{"access_token":"ya29.a0AfB","expires_in":3599}"#),
            r#"{"access_token":"<redacted>","expires_in":3599}"#
        );
        assert_eq!(
            redact("Authorization: Bearer abc.def"),
            "Authorization: Bearer <redacted>"
        );
        assert_eq!(
            redact("password=hunter2&user=x"),
            "password=<redacted>&user=x"
        );
        assert_eq!(
            redact(r#"{"token": "s3cr3t"}"#),
            r#"{"token": "<redacted>"}"#
        );
        assert_eq!(
            redact("refresh_token: 1//0gAb"),
            "refresh_token: <redacted>"
        );
    }

    #[test]
    fn long_ids_are_removed() {
        assert_eq!(
            redact(
                "message AAMkAGI2TG93AAA1YjQ2LTkxYjgtNDQxNy1iZWEyLWM0YzM3ZTI0NWJjZQBGAAAAAACP= gone"
            ),
            "message <id> gone"
        );
        assert_eq!(
            redact("account 5d9f1c2e-8a7b-4c3d-9e0f-1a2b3c4d5e6f"),
            "account <id>"
        );
    }

    #[test]
    fn ordinary_lines_stay() {
        for line in [
            "the outbox did not load: database is locked",
            "account 3 stays on IMAP for now: error code 500",
            "a calendar was not refreshed: 503 Service Unavailable",
            "token expired",
            "cannot refresh the token: invalid_grant",
            "src/service/calendar.rs:306:21",
            "hyperbox_core_profile_settings_file_of_the_profile",
            "@ alone, a@b, x@localhost",
            "日本語のエラー: 接続できません",
        ] {
            assert_eq!(redact(line), line);
        }
    }

    #[test]
    fn a_redacted_line_stays_the_same() {
        let once = redact("token=abc for ana@example.com at https://example.com/a?b Bearer x");
        assert_eq!(redact(&once), once);
    }

    #[test]
    fn the_home_folder_becomes_a_tilde() {
        let Ok(home) = std::env::var("HOME") else {
            return;
        };
        if home.len() > 1 {
            assert_eq!(
                redact(&format!("cannot write {home}/.hyperbox/logs")),
                "cannot write ~/.hyperbox/logs"
            );
        }
    }
}
