//! Print-ready HTML assembly, image inlining, and filename sanitization for saving messages as PDF.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use hyperbox_core::contract::model::{Address, MessageBody, MessageMeta};
use jiff::tz::TimeZone;
use reqwest::{Client, StatusCode, redirect};

const FILENAME_FALLBACK: &str = "message";
const FILENAME_MAX_LEN: usize = 80;
const MAX_INLINED_IMAGES: usize = 24;
const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;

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

fn header_block(meta: &MessageMeta) -> String {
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
        "<div style=\"font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif; color: #18181b; background: #ffffff; margin: 0 0 16px 0; padding: 0 0 12px 0; border-bottom: 1px solid #e4e4e7; text-align: left;\">\
         <div style=\"font-size: 18px; font-weight: 600; margin: 0 0 6px 0; color: #09090b;\">{}</div>\
         <div style=\"font-size: 12px; color: #52525b; line-height: 1.5;\">\
         <div><strong style=\"color: #27272a;\">From:</strong> {}</div>",
        escape_html(subject),
        escape_html(&from),
    );
    if !to.is_empty() {
        header.push_str(&format!(
            "<div><strong style=\"color: #27272a;\">To:</strong> {}</div>",
            escape_html(&to)
        ));
    }
    if !cc.is_empty() {
        header.push_str(&format!(
            "<div><strong style=\"color: #27272a;\">Cc:</strong> {}</div>",
            escape_html(&cc)
        ));
    }
    if !date.is_empty() {
        header.push_str(&format!(
            "<div><strong style=\"color: #27272a;\">Date:</strong> {}</div>",
            escape_html(&date)
        ));
    }
    header.push_str("</div></div>");
    header
}

/// Finds the byte index right after the opening `<body...>` tag (case-insensitive), if present.
fn body_open_end(html: &str) -> Option<usize> {
    let lower = html.to_ascii_lowercase();
    let mut search = 0;
    while let Some(pos) = lower[search..].find("<body") {
        let start = search + pos;
        let next = lower.as_bytes().get(start + 5).copied();
        if matches!(next, Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/')) {
            if let Some(gt) = lower[start..].find('>') {
                return Some(start + gt + 1);
            }
        }
        search = start + 5;
    }
    None
}

/// Builds a self-contained print-ready HTML document for a single message, preserving the
/// message's own `<head>` and `<style>` rules when present.
pub fn build_print_html(meta: &MessageMeta, body: &MessageBody) -> String {
    let header = header_block(meta);

    if let Some(html) = body.html.as_deref().filter(|s| !s.trim().is_empty()) {
        if let Some(insert_at) = body_open_end(html) {
            let mut out = String::with_capacity(html.len() + header.len());
            out.push_str(&html[..insert_at]);
            out.push_str(&header);
            out.push_str(&html[insert_at..]);
            return out;
        }
        return format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"></head>\
             <body style=\"background: #ffffff; color: #111111; font-family: sans-serif; font-size: 14px; margin: 0;\">\
             {header}{html}</body></html>"
        );
    }

    let content = if let Some(text) = body.text.as_deref().filter(|s| !s.trim().is_empty()) {
        format!(
            "<pre style=\"font-family: sans-serif; white-space: pre-wrap; font-size: 13px; line-height: 1.5; color: #111111;\">{}</pre>",
            escape_html(text)
        )
    } else {
        "<p style=\"color: #71717a; font-style: italic;\">(Empty message)</p>".to_string()
    };

    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"></head>\
         <body style=\"background: #ffffff; color: #111111; font-family: sans-serif; font-size: 14px; margin: 0;\">\
         {header}{content}</body></html>"
    )
}

/// Extracts unique `http:`, `https:`, and `cid:` image `src` values from HTML.
fn extract_image_srcs(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let bytes = html.as_bytes();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut pos = 0;

    while let Some(idx) = lower[pos..].find("src=") {
        let mut i = pos + idx + 4;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let (val, next_pos) = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            let start = i + 1;
            let Some(end_rel) = bytes[start..].iter().position(|&b| b == quote) else {
                break;
            };
            (&html[start..start + end_rel], start + end_rel + 1)
        } else {
            let start = i;
            let end_rel = bytes[start..]
                .iter()
                .position(|&b| b.is_ascii_whitespace() || b == b'>')
                .unwrap_or(bytes.len() - start);
            (&html[start..start + end_rel], start + end_rel)
        };
        pos = next_pos;

        let trimmed = val.trim();
        let lower_src = trimmed.to_ascii_lowercase();
        if (lower_src.starts_with("https://")
            || lower_src.starts_with("http://")
            || lower_src.starts_with("cid:"))
            && seen.insert(trimmed.to_string())
        {
            out.push(trimmed.to_string());
            if out.len() >= MAX_INLINED_IMAGES {
                break;
            }
        }
    }
    out
}

fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    let head = std::str::from_utf8(&bytes[..bytes.len().min(256)]).unwrap_or("");
    let trimmed = head.trim_start();
    if trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg")) {
        return Some("image/svg+xml");
    }
    None
}

async fn download_image(client: &Client, raw_url: &str) -> Option<Vec<u8>> {
    let url = raw_url.replace("&amp;", "&");
    let mut response = client.get(&url).send().await.ok()?;
    if response.status() != StatusCode::OK {
        return None;
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_IMAGE_BYTES as u64)
    {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > MAX_IMAGE_BYTES - body.len() {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

/// Downloads `http:`/`https:` images and resolves `cid:` parts referenced in `html`, replacing
/// them with inline `data:` URIs so PDF rendering reproduces the message's images offline.
pub async fn inline_images<F, Fut>(html: &str, mut resolve_cid: F) -> String
where
    F: FnMut(String) -> Fut,
    Fut: std::future::Future<Output = Option<Vec<u8>>>,
{
    let srcs = extract_image_srcs(html);
    if srcs.is_empty() {
        return html.to_string();
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(5))
        .redirect(redirect::Policy::limited(5))
        .build()
        .ok();

    let mut replacements: HashMap<String, String> = HashMap::new();
    for src in srcs {
        let bytes = if src.to_ascii_lowercase().starts_with("cid:") {
            resolve_cid(src.clone()).await
        } else if let Some(ref client) = client {
            download_image(client, &src).await
        } else {
            None
        };
        let Some(bytes) = bytes else {
            continue;
        };
        let Some(mime) = sniff_image_mime(&bytes) else {
            continue;
        };
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        replacements.insert(src, format!("data:{mime};base64,{b64}"));
    }

    let mut out = html.to_string();
    for (src, data_uri) in replacements {
        out = out.replace(&src, &data_uri);
    }
    out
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
    fn build_print_html_injects_header_inside_existing_body() {
        let meta = sample_meta("Receipt");
        let body = MessageBody {
            text: None,
            html: Some(
                "<!DOCTYPE html><html><head><style>.t{color:red}</style></head><body class=\"mail\"><p>Total</p></body></html>"
                    .into(),
            ),
            missing: false,
        };
        let doc = build_print_html(&meta, &body);
        assert!(doc.contains("<style>.t{color:red}</style>"));
        let body_idx = doc.find("<body class=\"mail\">").unwrap();
        let header_idx = doc.find("Receipt").unwrap();
        let content_idx = doc.find("<p>Total</p>").unwrap();
        assert!(body_idx < header_idx && header_idx < content_idx);
    }

    #[test]
    fn extract_image_srcs_finds_http_https_and_cid() {
        let html = r#"<img src="https://example.com/a.png"><img src='cid:logo1'><img src="data:image/png;base64,AAA">"#;
        let srcs = extract_image_srcs(html);
        assert_eq!(srcs, vec!["https://example.com/a.png", "cid:logo1"]);
    }
}
