//! Print-ready HTML assembly and filename sanitization for saving messages as PDF.

use std::path::PathBuf;

use hyperbox_core::contract::model::{Address, MessageBody, MessageMeta};
use jiff::tz::TimeZone;

const FILENAME_FALLBACK: &str = "message";
const FILENAME_MAX_LEN: usize = 80;

/// Turns a message subject into a safe `.pdf` filename.
pub fn pdf_filename(subject: &str) -> String {
    let mut cleaned: String = subject
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\n' | '\r' | '\t' => '-',
            _ => c,
        })
        .collect();

    cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        cleaned = FILENAME_FALLBACK.to_string();
    }
    if cleaned.chars().count() > FILENAME_MAX_LEN {
        cleaned = cleaned
            .chars()
            .take(FILENAME_MAX_LEN)
            .collect::<String>()
            .trim()
            .to_string();
        if cleaned.is_empty() {
            cleaned = FILENAME_FALLBACK.to_string();
        }
    }
    format!("{cleaned}.pdf")
}

/// Ensures the chosen output path ends with `.pdf`.
pub fn ensure_pdf_extension(mut path: PathBuf) -> PathBuf {
    let has_pdf = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    if !has_pdf {
        let mut os = path.into_os_string();
        os.push(".pdf");
        path = PathBuf::from(os);
    }
    path
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn format_address(addr: &Address) -> String {
    match addr
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        Some(name) => format!("{name} <{}>", addr.email),
        None => addr.email.clone(),
    }
}

fn format_addresses(addrs: &[Address]) -> String {
    addrs
        .iter()
        .map(format_address)
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_date(timestamp: i64) -> String {
    if timestamp <= 0 {
        return String::new();
    }
    jiff::Timestamp::from_second(timestamp)
        .ok()
        .map(|ts| {
            ts.to_zoned(TimeZone::system())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

/// Builds a self-contained print-ready HTML document for a single message.
pub fn build_print_html(meta: &MessageMeta, body: &MessageBody) -> String {
    let subject = if meta.subject.trim().is_empty() {
        "(No subject)"
    } else {
        meta.subject.trim()
    };
    let from = format_address(&meta.from);
    let to = format_addresses(&meta.to);
    let cc = format_addresses(&meta.cc);
    let date = format_date(meta.date);

    let mut header = format!(
        "<div style=\"font-family: sans-serif; color: #111; margin-bottom: 14px; padding-bottom: 10px; border-bottom: 1px solid #d4d4d8;\">\
         <h1 style=\"font-size: 16pt; margin: 0 0 8px 0;\">{}</h1>\
         <div style=\"font-size: 9.5pt; color: #3f3f46; line-height: 1.5;\">\
         <div><strong>From:</strong> {}</div>",
        escape_html(subject),
        escape_html(&from),
    );
    if !to.is_empty() {
        header.push_str(&format!(
            "<div><strong>To:</strong> {}</div>",
            escape_html(&to)
        ));
    }
    if !cc.is_empty() {
        header.push_str(&format!(
            "<div><strong>Cc:</strong> {}</div>",
            escape_html(&cc)
        ));
    }
    if !date.is_empty() {
        header.push_str(&format!(
            "<div><strong>Date:</strong> {}</div>",
            escape_html(&date)
        ));
    }
    header.push_str("</div></div>");

    let content = if let Some(html) = body.html.as_deref().filter(|s| !s.trim().is_empty()) {
        html.to_string()
    } else if let Some(text) = body.text.as_deref().filter(|s| !s.trim().is_empty()) {
        format!(
            "<pre style=\"font-family: sans-serif; white-space: pre-wrap; font-size: 10pt; line-height: 1.5; color: #111;\">{}</pre>",
            escape_html(text)
        )
    } else {
        "<p style=\"color: #71717a; font-style: italic;\">(Empty message)</p>".to_string()
    };

    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"></head>\
         <body style=\"background: #ffffff; color: #111111; font-family: sans-serif; font-size: 10pt;\">\
         {header}\
         <div class=\"message-body\">{content}</div>\
         </body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_core::contract::model::{AccountId, MessageId};

    fn sample_meta(subject: &str) -> MessageMeta {
        MessageMeta {
            id: MessageId(1),
            account: AccountId(1),
            remote_id: "1".into(),
            message_id: None,
            in_reply_to: None,
            references: Vec::new(),
            provider_thread: None,
            subject: subject.into(),
            from: Address {
                name: Some("Alex Example".into()),
                email: "alex@example.com".into(),
            },
            reply_to: Vec::new(),
            to: vec![Address {
                name: None,
                email: "sam@example.com".into(),
            }],
            cc: Vec::new(),
            bcc: Vec::new(),
            date: 1_700_000_000,
            snippet: String::new(),
            size: 0,
            flags: Default::default(),
            folders: Vec::new(),
            automated: false,
            list_post: None,
            attachments: Vec::new(),
        }
    }

    #[test]
    fn pdf_filename_sanitizes_and_bounds_subject() {
        assert_eq!(pdf_filename("Invoice #42: Q1/Q2"), "Invoice #42- Q1-Q2.pdf");
        assert_eq!(pdf_filename("   ...  "), "message.pdf");
        assert_eq!(pdf_filename(""), "message.pdf");
        let long = "a".repeat(120);
        assert_eq!(pdf_filename(&long).len(), FILENAME_MAX_LEN + 4);
    }

    #[test]
    fn ensure_pdf_extension_appends_when_missing() {
        assert_eq!(
            ensure_pdf_extension(PathBuf::from("/tmp/report")),
            PathBuf::from("/tmp/report.pdf")
        );
        assert_eq!(
            ensure_pdf_extension(PathBuf::from("/tmp/report.PDF")),
            PathBuf::from("/tmp/report.PDF")
        );
    }

    #[test]
    fn build_print_html_escapes_headers_and_renders_plain_fallback() {
        let meta = sample_meta("Hello <script>alert(1)</script>");
        let body = MessageBody {
            text: Some("Line 1\n<b>not html</b>".into()),
            html: None,
            missing: false,
        };
        let doc = build_print_html(&meta, &body);
        assert!(doc.contains("Hello &lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(doc.contains("&lt;b&gt;not html&lt;/b&gt;"));
        assert!(doc.contains("Alex Example &lt;alex@example.com&gt;"));
    }

    #[test]
    fn build_print_html_uses_html_body_when_present() {
        let meta = sample_meta("Receipt");
        let body = MessageBody {
            text: Some("plain".into()),
            html: Some("<p>Total: <strong>42 EUR</strong></p>".into()),
            missing: false,
        };
        let doc = build_print_html(&meta, &body);
        assert!(doc.contains("<p>Total: <strong>42 EUR</strong></p>"));
    }
}
