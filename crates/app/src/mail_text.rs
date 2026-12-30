//! A thread as text for the clipboard: "Copy email" (plain text) and "Copy as Markdown". The input is
//! the thread as the reader gives it (`Host::read_thread`): the subject, then each message with its
//! sender, recipients, date, attachments and text. Pure functions, so the copy has what the reader
//! shows and nothing else.

use serde_json::Value;

/// One message of the thread, read from the reader's JSON.
struct Part {
    from: String,
    to: Vec<String>,
    cc: Vec<String>,
    date: String,
    attachments: Vec<String>,
    /// `None` when the body is not downloaded.
    text: Option<String>,
    /// The reader cut the text (a very long one).
    cut: bool,
}

/// The thread as plain text: the subject, then each message after a rule.
pub fn plain(thread: &Value) -> String {
    let mut messages = Vec::new();
    for part in parts(thread) {
        let mut lines = vec![format!("From: {}", part.from)];
        if !part.to.is_empty() {
            lines.push(format!("To: {}", part.to.join(", ")));
        }
        if !part.cc.is_empty() {
            lines.push(format!("Cc: {}", part.cc.join(", ")));
        }
        lines.push(format!("Date: {}", part.date));
        if !part.attachments.is_empty() {
            lines.push(format!("Attachments: {}", part.attachments.join(", ")));
        }
        messages.push(format!("{}\n\n{}", lines.join("\n"), body(&part, false)));
    }
    with_subject(&subject(thread), messages)
}

/// The thread as Markdown: the subject as a heading, then each message with its header line.
pub fn markdown(thread: &Value) -> String {
    let mut messages = Vec::new();
    for part in parts(thread) {
        let mut head = vec![format!("**From:** {}", part.from)];
        if !part.to.is_empty() {
            head.push(format!("**To:** {}", part.to.join(", ")));
        }
        if !part.cc.is_empty() {
            head.push(format!("**Cc:** {}", part.cc.join(", ")));
        }
        head.push(format!("**Date:** {}", part.date));
        if !part.attachments.is_empty() {
            head.push(format!("**Attachments:** {}", part.attachments.join(", ")));
        }
        messages.push(format!("{}\n\n{}", head.join(" · "), body(&part, true)));
    }
    with_subject(&format!("# {}", subject(thread)), messages)
}

/// The heading, then the messages, each after a rule (none before the first).
fn with_subject(heading: &str, messages: Vec<String>) -> String {
    let mut text = heading.to_owned();
    for (index, message) in messages.iter().enumerate() {
        text.push_str(if index == 0 { "\n\n" } else { "\n\n---\n\n" });
        text.push_str(message);
    }
    text
}

fn subject(thread: &Value) -> String {
    let subject = text_of(&thread["subject"]);
    if subject.is_empty() {
        "(no subject)".to_owned()
    } else {
        subject
    }
}

fn parts(thread: &Value) -> Vec<Part> {
    thread["messages"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|message| Part {
                    from: text_of(&message["from"]),
                    to: strings(&message["to"]),
                    cc: strings(&message["cc"]),
                    date: text_of(&message["date"]),
                    attachments: message["attachments"]
                        .as_array()
                        .map(|list| {
                            list.iter()
                                .filter_map(|a| a["name"].as_str())
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default(),
                    text: message["text"].as_str().map(str::to_owned),
                    cut: message["text_cut"].as_bool().unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn body(part: &Part, markdown: bool) -> String {
    match &part.text {
        Some(text) if part.cut => format!("{}\n\n[The text is cut.]", text.trim_end()),
        Some(text) => text.trim_end().to_owned(),
        None if markdown => "*The text is not downloaded.*".to_owned(),
        None => "[The text is not downloaded.]".to_owned(),
    }
}

fn text_of(value: &Value) -> String {
    value.as_str().unwrap_or("").trim().to_owned()
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn thread() -> Value {
        json!({
            "subject": "Flight change for Friday",
            "messages": [
                {
                    "from": "Ann <ann@example.com>",
                    "to": ["markus@example.com"],
                    "cc": [],
                    "date": "2026-12-28 09:00",
                    "attachments": [{ "name": "ticket.pdf" }],
                    "text": "The flight moved to 18:00.\n",
                    "text_cut": false,
                    "not_downloaded": false,
                },
                {
                    "from": "Markus <markus@example.com>",
                    "to": ["ann@example.com"],
                    "cc": ["team@example.com"],
                    "date": "2026-12-28 10:00",
                    "attachments": [],
                    "text": null,
                    "text_cut": false,
                    "not_downloaded": true,
                },
            ],
        })
    }

    #[test]
    fn plain_text_has_the_subject_and_every_message_with_its_header() {
        let text = plain(&thread());
        assert!(text.starts_with("Flight change for Friday\n\nFrom: Ann <ann@example.com>"));
        assert!(
            text.contains(
                "To: markus@example.com\nDate: 2026-12-28 09:00\nAttachments: ticket.pdf"
            )
        );
        assert!(text.contains("The flight moved to 18:00."));
        assert!(text.contains("Cc: team@example.com"));
        assert!(text.contains("[The text is not downloaded.]"));
        assert_eq!(text.matches("\n\n---\n\n").count(), 1);
    }

    #[test]
    fn markdown_has_a_heading_and_bold_header_lines() {
        let text = markdown(&thread());
        assert!(text.starts_with("# Flight change for Friday\n\n**From:** Ann <ann@example.com> · **To:** markus@example.com"));
        assert!(text.contains("**Attachments:** ticket.pdf"));
        assert!(text.contains("*The text is not downloaded.*"));
    }

    #[test]
    fn a_thread_without_subject_or_messages_still_copies() {
        let empty = json!({ "subject": null, "messages": [] });
        assert_eq!(plain(&empty), "(no subject)");
        assert_eq!(markdown(&empty), "# (no subject)");
    }

    #[test]
    fn a_cut_text_says_so() {
        let cut = json!({ "subject": "Long", "messages": [{ "from": "A", "to": [], "cc": [], "date": "", "attachments": [],
            "text": "start", "text_cut": true }] });
        assert!(plain(&cut).ends_with("start\n\n[The text is cut.]"));
    }
}
