//! The header above each message in a saved PDF.

use hyperbox_core::contract::model::{Address, MessageMeta};
use jiff::tz::TimeZone;

const HEADER_STYLE: &str = "<style>.hb-pdf{color:var(--hb-fg);padding:0 0 10px;\
    border-bottom:1px solid var(--hb-quote)}.hb-pdf h1{font-size:18px;font-weight:600;\
    margin:0 0 8px}.hb-pdf div{color:var(--hb-muted);font-size:12px;line-height:18px}\
    .hb-pdf b{color:var(--hb-fg);font-weight:600}</style>";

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

/// A message's header: the subject (on the first message only), then From, To, Cc and Date.
pub(super) fn header(meta: &MessageMeta, subject: bool) -> String {
    let mut out = format!("{HEADER_STYLE}<div class=\"hb-pdf\">");
    if subject {
        let text = meta.subject.trim();
        let text = if text.is_empty() {
            "(No subject)"
        } else {
            text
        };
        out.push_str(&format!("<h1>{}</h1>", escape_html(text)));
    }
    let rows = [
        ("From", format_address(&meta.from)),
        ("To", format_addresses(&meta.to)),
        ("Cc", format_addresses(&meta.cc)),
        ("Date", format_date(meta.date)),
    ];
    for (label, value) in rows.iter().filter(|(_, value)| !value.is_empty()) {
        out.push_str(&format!(
            "<div><b>{label}:</b> {}</div>",
            escape_html(value)
        ));
    }
    out.push_str("</div>");
    out
}
