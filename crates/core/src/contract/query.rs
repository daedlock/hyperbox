//! The query language of search and Views (CONTEXT.md: a View is a saved query).
//!
//! `flight from:lina is:unread -in:archive has:attachment after:2026-01-01 "gate change"`
//!
//! A query is a list of clauses, all of which must hold. Free words match the subject, the
//! people and the body (full-text). `-` negates a clause. Quotes make a phrase.

use serde::{Deserialize, Serialize};

use super::model::{AccountId, FolderRole, Timestamp};
use super::{Error, Result};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    pub clauses: Vec<Clause>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clause {
    pub negated: bool,
    pub term: Term,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Term {
    /// A word or a quoted phrase: full-text over subject, names, addresses and body.
    Text(String),
    /// The final unquoted word in an interactive local search.
    TextPrefix(String),
    /// `from:` a name or address part.
    From(String),
    /// `to:` matches To and Cc.
    To(String),
    Subject(String),
    /// `in:inbox`, `in:sent`… (a role), or `in:"Travel"` (a Folder name).
    In(FolderRef),
    /// `is:unread`, `is:starred`, `is:automated`.
    Is(State),
    /// `has:attachment`.
    HasAttachment,
    /// `after:2026-01-01` (inclusive, start of day UTC) and `before:` (exclusive).
    After(Timestamp),
    Before(Timestamp),
    /// One Account only (set by the UI, not typed).
    Account(AccountId),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FolderRef {
    Role(FolderRole),
    Name(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Unread,
    Starred,
    Automated,
}

impl Query {
    /// The Unified Inbox: every Account's inbox, newest first.
    pub fn unified_inbox() -> Self {
        Self {
            clauses: vec![Clause {
                negated: false,
                term: Term::In(FolderRef::Role(FolderRole::Inbox)),
            }],
        }
    }

    /// Adds a clause that must hold.
    pub fn and(mut self, term: Term) -> Self {
        self.clauses.push(Clause {
            negated: false,
            term,
        });
        self
    }
}

/// Parses what people type in the search field. An unknown `key:` is plain text, so a word with
/// a colon still searches. A bad value (`after:soon`) is [`Error::Invalid`] with a message for
/// people.
///
/// `in:` takes a role word (`in:inbox`) unless the value is quoted: `in:"Inbox"` is a Folder
/// name. An open quote runs to the end of the input. At most 64 clauses (a quoted phrase is
/// one): each one is a test in the store's query.
pub fn parse(input: &str) -> Result<Query> {
    let clauses: Vec<Clause> = tokens(input)
        .iter()
        .filter_map(|raw| clause(raw).transpose())
        .collect::<Result<_>>()?;
    if clauses.len() > MAX_CLAUSES {
        return Err(Error::Invalid(format!(
            "The search has {} words. Use {MAX_CLAUSES} words or fewer.",
            clauses.len()
        )));
    }
    Ok(Query { clauses })
}

/// Interactive search matches the start of the last unfinished word. Saved views, quoted
/// phrases, negations and completed words retain their exact matching semantics.
pub fn parse_search(input: &str) -> Result<Query> {
    let mut query = parse(input)?;
    if input.ends_with(char::is_whitespace) {
        return Ok(query);
    }
    if let Some(Clause {
        negated: false,
        term,
    }) = query.clauses.last_mut()
        && let Term::Text(word) = term
        && input.split_whitespace().next_back() == Some(word.as_str())
    {
        *term = Term::TextPrefix(std::mem::take(word));
    }
    Ok(query)
}

const MAX_CLAUSES: usize = 64;

/// Splits on whitespace outside quotes. Quotes stay in the tokens.
fn tokens(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut token = String::new();
    let mut quoted = false;
    for c in input.chars() {
        if c == '"' {
            quoted = !quoted;
        }
        if c.is_whitespace() && !quoted {
            if !token.is_empty() {
                out.push(std::mem::take(&mut token));
            }
        } else {
            token.push(c);
        }
    }
    if !token.is_empty() {
        out.push(token);
    }
    out
}

/// One token as a clause, or `None` when nothing is left to search for (`-`, `""`).
fn clause(raw: &str) -> Result<Option<Clause>> {
    let (negated, raw) = match raw.strip_prefix('-') {
        Some(rest) if !rest.is_empty() => (true, rest),
        _ => (false, raw),
    };
    let keyed = match raw.split_once(':') {
        Some((key, value)) if !key.starts_with('"') => keyed(key, value)?,
        _ => None,
    };
    let term = keyed.unwrap_or_else(|| Term::Text(unquote(raw)));
    Ok(match term {
        Term::Text(t) if t.trim().is_empty() || t == "-" => None,
        term => Some(Clause { negated, term }),
    })
}

fn unquote(value: &str) -> String {
    value.replace('"', "")
}

/// A known `key:value`, or `None` for an unknown key (plain text).
fn keyed(key: &str, value: &str) -> Result<Option<Term>> {
    let key = key.to_ascii_lowercase();
    if !matches!(
        key.as_str(),
        "from" | "to" | "subject" | "in" | "is" | "has" | "after" | "before"
    ) {
        return Ok(None);
    }
    let quoted = value.starts_with('"');
    let value = unquote(value).trim().to_string();
    if value.is_empty() {
        return Err(Error::Invalid(format!("Type a value after \"{key}:\".")));
    }
    let lower = value.to_ascii_lowercase();
    let unknown =
        |hint: &str| Error::Invalid(format!("\"{key}:{value}\" is not known. Use {hint}."));
    Ok(Some(match key.as_str() {
        "from" => Term::From(value),
        "to" => Term::To(value),
        "subject" => Term::Subject(value),
        "in" => match role(&lower) {
            Some(role) if !quoted => Term::In(FolderRef::Role(role)),
            _ => Term::In(FolderRef::Name(value)),
        },
        "is" => Term::Is(match lower.as_str() {
            "unread" => State::Unread,
            "starred" => State::Starred,
            "automated" => State::Automated,
            _ => return Err(unknown("is:unread, is:starred or is:automated")),
        }),
        "has" => match lower.as_str() {
            "attachment" => Term::HasAttachment,
            _ => return Err(unknown("has:attachment")),
        },
        "after" => Term::After(day(&key, &value)?),
        _ => Term::Before(day(&key, &value)?),
    }))
}

fn role(word: &str) -> Option<FolderRole> {
    Some(match word {
        "inbox" => FolderRole::Inbox,
        "sent" => FolderRole::Sent,
        "drafts" => FolderRole::Drafts,
        "archive" => FolderRole::Archive,
        "trash" => FolderRole::Trash,
        "spam" => FolderRole::Spam,
        "all" => FolderRole::All,
        "starred" => FolderRole::Starred,
        "important" => FolderRole::Important,
        _ => return None,
    })
}

/// `YYYY-MM-DD` as the start of that day, UTC.
fn day(key: &str, value: &str) -> Result<Timestamp> {
    let bad = || {
        Error::Invalid(format!(
            "\"{key}:{value}\" is not a date. Use a date like {key}:2026-01-31."
        ))
    };
    let mut parts = value.split('-');
    let mut number = |len: usize| {
        parts
            .next()
            .filter(|p| p.len() == len && p.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|p| p.parse::<i64>().ok())
            .ok_or_else(bad)
    };
    let (y, m, d) = (number(4)?, number(2)?, number(2)?);
    if parts.next().is_some() {
        return Err(bad());
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let month_days = match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return Err(bad()),
    };
    if !(1..=month_days).contains(&d) {
        return Err(bad());
    }
    Ok(days_from_civil(y, m, d) * 86_400)
}

/// Days since 1970-01-01 (Howard Hinnant's `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms(input: &str) -> Vec<(bool, Term)> {
        parse(input)
            .unwrap()
            .clauses
            .into_iter()
            .map(|c| (c.negated, c.term))
            .collect()
    }

    fn text(t: &str) -> (bool, Term) {
        (false, Term::Text(t.into()))
    }

    fn invalid(input: &str) -> String {
        match parse(input) {
            Err(Error::Invalid(m)) => m,
            other => panic!("{input:?} gave {other:?}"),
        }
    }

    #[test]
    fn empty_input_is_an_empty_query() {
        assert_eq!(parse("").unwrap(), Query::default());
        assert_eq!(parse("  \t ").unwrap(), Query::default());
    }

    #[test]
    fn words_and_phrases() {
        assert_eq!(
            terms(r#"flight  "gate change" to"#),
            vec![text("flight"), text("gate change"), text("to")]
        );
    }

    #[test]
    fn an_open_quote_runs_to_the_end() {
        assert_eq!(terms(r#"a "b c"#), vec![text("a"), text("b c")]);
    }

    #[test]
    fn empty_clauses_are_dropped() {
        assert_eq!(terms(r#"- -- "" a"#), vec![text("a")]);
    }

    #[test]
    fn minus_negates_any_clause() {
        assert_eq!(
            terms(r#"-spam -"big sale" -from:lina -in:archive -is:unread -has:attachment"#),
            vec![
                (true, Term::Text("spam".into())),
                (true, Term::Text("big sale".into())),
                (true, Term::From("lina".into())),
                (true, Term::In(FolderRef::Role(FolderRole::Archive))),
                (true, Term::Is(State::Unread)),
                (true, Term::HasAttachment),
            ]
        );
    }

    #[test]
    fn people_and_subject() {
        assert_eq!(
            terms(r#"from:lina@example.com To:"Sam Lee" subject:report SUBJECT:"weekly sync""#),
            vec![
                (false, Term::From("lina@example.com".into())),
                (false, Term::To("Sam Lee".into())),
                (false, Term::Subject("report".into())),
                (false, Term::Subject("weekly sync".into())),
            ]
        );
    }

    #[test]
    fn in_takes_a_role_or_a_name() {
        assert_eq!(
            terms(r#"in:inbox in:Sent in:travel in:"Inbox" in:"Work stuff""#),
            vec![
                (false, Term::In(FolderRef::Role(FolderRole::Inbox))),
                (false, Term::In(FolderRef::Role(FolderRole::Sent))),
                (false, Term::In(FolderRef::Name("travel".into()))),
                (false, Term::In(FolderRef::Name("Inbox".into()))),
                (false, Term::In(FolderRef::Name("Work stuff".into()))),
            ]
        );
        for (word, role) in [
            ("drafts", FolderRole::Drafts),
            ("archive", FolderRole::Archive),
            ("trash", FolderRole::Trash),
            ("spam", FolderRole::Spam),
            ("all", FolderRole::All),
            ("starred", FolderRole::Starred),
            ("important", FolderRole::Important),
        ] {
            assert_eq!(
                terms(&format!("in:{word}")),
                vec![(false, Term::In(FolderRef::Role(role)))]
            );
        }
    }

    #[test]
    fn is_and_has() {
        assert_eq!(
            terms("is:unread is:Starred is:automated has:attachment"),
            vec![
                (false, Term::Is(State::Unread)),
                (false, Term::Is(State::Starred)),
                (false, Term::Is(State::Automated)),
                (false, Term::HasAttachment),
            ]
        );
    }

    #[test]
    fn dates_are_the_start_of_the_day_utc() {
        assert_eq!(
            terms("after:1970-01-01 before:2026-01-01 after:2024-02-29 before:2000-03-01"),
            vec![
                (false, Term::After(0)),
                (false, Term::Before(1_767_225_600)),
                (false, Term::After(1_709_164_800)),
                (false, Term::Before(951_868_800)),
            ]
        );
        assert_eq!(
            terms("before:1969-12-31"),
            vec![(false, Term::Before(-86_400))]
        );
    }

    #[test]
    fn unknown_keys_are_text() {
        assert_eq!(
            terms(r#"re:hello cc:me 10:30 "a:b" :x"#),
            vec![
                text("re:hello"),
                text("cc:me"),
                text("10:30"),
                text("a:b"),
                text(":x"),
            ]
        );
    }

    #[test]
    fn bad_values_are_invalid_with_a_message() {
        assert_eq!(
            invalid("after:soon"),
            r#""after:soon" is not a date. Use a date like after:2026-01-31."#
        );
        for bad in [
            "before:2026-1-01",
            "after:2026-13-01",
            "after:2026-00-10",
            "after:2025-02-29",
            "after:2026-04-31",
            "after:2026-01-01x",
            "after:2026-01-01-01",
            "after:+026-01-01",
        ] {
            assert!(invalid(bad).contains("is not a date"), "{bad}");
        }
        assert_eq!(
            invalid("is:read"),
            r#""is:read" is not known. Use is:unread, is:starred or is:automated."#
        );
        assert_eq!(
            invalid("has:pdf"),
            r#""has:pdf" is not known. Use has:attachment."#
        );
        assert_eq!(invalid("from:"), r#"Type a value after "from:"."#);
        assert_eq!(invalid(r#"in:"""#), r#"Type a value after "in:"."#);
    }

    #[test]
    fn a_pasted_paragraph_has_too_many_words() {
        let paragraph = "Dear team, thank you for the meeting today. ".repeat(10);
        assert_eq!(
            invalid(&paragraph),
            "The search has 80 words. Use 64 words or fewer."
        );
        let quoted = format!("\"{paragraph}\"");
        assert_eq!(parse(&quoted).unwrap().clauses.len(), 1);
        let most = vec!["word"; 64].join(" ");
        assert_eq!(parse(&most).unwrap().clauses.len(), 64);
    }

    #[test]
    fn the_example_query() {
        let q = parse(
            r#"flight from:lina is:unread -in:archive has:attachment after:2026-01-01 "gate change""#,
        )
        .unwrap();
        assert_eq!(q.clauses.len(), 7);
        assert!(q.clauses.iter().filter(|c| c.negated).count() == 1);
        assert_eq!(q.clauses[6].term, Term::Text("gate change".into()));
    }
}
