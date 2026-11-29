//! Translate the parsed query to Gmail search operators. Gmail accepts UTC dates as epoch
//! seconds. Quoted literals keep free text (including an unknown "key:value") out of its grammar.
//! See https://developers.google.com/workspace/gmail/api/guides/filtering.

use crate::contract::model::FolderRole;
use crate::contract::query::{FolderRef, Query, State, Term};
use crate::contract::{Error, Result};

/// Gmail does not document an escape for a literal quote inside a quoted phrase. Refuse values
/// that could break out of the phrase, instead of asking the server a different question.
fn literal(text: &str) -> Result<String> {
    if text.is_empty()
        || text
            .chars()
            .any(|c| c.is_control() || c == '"' || c == '\\')
    {
        return Err(Error::Invalid(
            "Gmail cannot search for this literal.".into(),
        ));
    }
    Ok(format!(r#""{text}""#))
}

/// Require at least one of these operators. By De Morgan's law, negating the group excludes
/// each member separately. This also handles a computed Archive with the inverse polarity.
fn any(terms: &[&str], negated: bool) -> String {
    if negated {
        terms
            .iter()
            .map(|term| format!("-{term}"))
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        format!("{{{}}}", terms.join(" "))
    }
}

pub fn gmail_query(query: &Query) -> Result<String> {
    let mut parts = Vec::with_capacity(query.clauses.len());
    for clause in &query.clauses {
        let term = match &clause.term {
            Term::Text(text) | Term::TextPrefix(text) => literal(text)?,
            Term::From(text) => format!("from:{}", literal(text)?),
            Term::To(text) => {
                let text = literal(text)?;
                parts.push(any(
                    &[&format!("to:{text}"), &format!("cc:{text}")],
                    clause.negated,
                ));
                continue;
            }
            Term::Subject(text) => format!("subject:{}", literal(text)?),
            Term::Is(State::Unread) => "is:unread".into(),
            Term::Is(State::Starred) => "is:starred".into(),
            Term::Is(State::Automated) => {
                return Err(Error::Invalid(
                    "Gmail cannot search for is:automated.".into(),
                ));
            }
            Term::HasAttachment => "has:attachment".into(),
            Term::After(time) => format!("after:{time}"),
            Term::Before(time) => format!("before:{time}"),
            Term::In(FolderRef::Name(name)) => format!("label:{}", literal(name)?),
            Term::In(FolderRef::Role(role)) => match role {
                FolderRole::Inbox => "in:inbox",
                FolderRole::Sent => "in:sent",
                FolderRole::Drafts => "in:draft",
                FolderRole::Trash => "in:trash",
                FolderRole::Spam => "in:spam",
                FolderRole::Starred => "is:starred",
                FolderRole::Important => "is:important",
                FolderRole::All | FolderRole::Archive => {
                    let excluded: &[&str] = if *role == FolderRole::All {
                        &["in:trash", "in:spam"]
                    } else {
                        &["in:inbox", "in:sent", "in:draft", "in:trash", "in:spam"]
                    };
                    parts.push(any(excluded, !clause.negated));
                    continue;
                }
            }
            .into(),
            Term::Account(_) => {
                return Err(Error::Invalid(
                    "Select the account before searching Gmail.".into(),
                ));
            }
        };
        parts.push(if clause.negated {
            format!("-{term}")
        } else {
            term
        });
    }
    Ok(parts.join(" "))
}
