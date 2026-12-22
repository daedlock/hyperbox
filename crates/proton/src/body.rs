//! Decrypting one Proton message into the RFC 5322 bytes Hyperbox reads: the body, with the
//! attachments decrypted into MIME parts so the parser sees their names, sizes and bytes.

use crate::model::message::{Attachment, Message};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hyperbox_core::contract::{Error, Result};
use hyperbox_net::Lane;
use mail_parser::MessageParser;
use serde_json::Value;

use crate::auth::ProtonAccount;
use crate::error;
use crate::raw;

/// The decrypted message as RFC 5322.
pub(crate) async fn raw_message(
    account: &ProtonAccount,
    remote_id: &str,
    lane: Lane,
) -> Result<Vec<u8>> {
    let value = account
        .api
        .get_json(&format!("/mail/v4/messages/{remote_id}"), &[], lane)
        .await?;
    let msg: Message = serde_json::from_value(
        value
            .get("Message")
            .cloned()
            .ok_or_else(error::unreadable)?,
    )
    .map_err(|_| error::unreadable())?;
    let headers = raw::headers(&msg.meta);

    let addr = account
        .keys
        .address(&msg.meta.address_id)
        .or_else(|| account.keys.primary_address())
        .ok_or_else(|| Error::Invalid("The Proton account has no address key.".into()))?;
    let sender_pubs = if msg.meta.sender.address.is_empty() {
        Vec::new()
    } else {
        sender_keys(account, &msg.meta.sender.address, lane).await
    };
    let provider = crate::crypto::provider();
    let (decrypted, _verdict) = if msg.body.is_empty() {
        (String::new(), crate::crypto::Verdict::Unsigned)
    } else {
        crate::crypto::decrypt_body(&provider, addr, &sender_pubs, &msg.body)
            .map_err(|_| Error::Invalid("The Proton message body could not be decrypted.".into()))?
    };
    let (content_type, body) = body_content(&msg.mime_type, &decrypted);

    let mut attachments: Vec<(&Attachment, Vec<u8>)> = Vec::new();
    for attachment in &msg.attachments {
        let Some(key_packets) = attachment.key_packets.as_deref() else {
            continue;
        };
        if attachment.id.is_empty() {
            continue;
        }
        let data_packet = account
            .api
            .send_raw(
                reqwest::Method::GET,
                &format!("/mail/v4/attachments/{}", attachment.id),
                crate::api::Body::None,
                lane,
            )
            .await?;
        if let Ok(bytes) =
            crate::crypto::decrypt_attachment(&provider, addr, key_packets, &data_packet)
        {
            attachments.push((attachment, bytes));
        }
    }

    let mut out = headers;
    if attachments.is_empty() {
        out.push_str("MIME-Version: 1.0\r\n");
        out.push_str(&format!(
            "Content-Type: {content_type}; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n"
        ));
        out.push_str(&body);
    } else {
        let boundary = format!("=_hyperbox_proton_{}", sanitize(&msg.meta.id));
        out.push_str("MIME-Version: 1.0\r\n");
        out.push_str(&format!(
            "Content-Type: multipart/mixed; boundary=\"{boundary}\"\r\n\r\n"
        ));
        out.push_str(&format!("--{boundary}\r\n"));
        out.push_str(&format!(
            "Content-Type: {content_type}; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n"
        ));
        out.push_str(&body);
        out.push_str("\r\n");
        for (attachment, bytes) in attachments {
            out.push_str(&format!("--{boundary}\r\n"));
            let mime = attachment
                .mime_type
                .clone()
                .filter(|m| !m.trim().is_empty())
                .unwrap_or_else(|| "application/octet-stream".into());
            let name = raw::header_value(&attachment.name).replace('"', "'");
            out.push_str(&format!("Content-Type: {mime}; name=\"{name}\"\r\n"));
            let disposition = if attachment.is_inline() {
                "inline"
            } else {
                "attachment"
            };
            out.push_str(&format!(
                "Content-Disposition: {disposition}; filename=\"{name}\"\r\n"
            ));
            if let Some(cid) = attachment.content_id() {
                out.push_str(&format!("Content-ID: <{cid}>\r\n"));
            }
            out.push_str("Content-Transfer-Encoding: base64\r\n\r\n");
            out.push_str(&wrap_base64(&bytes));
            out.push_str("\r\n");
        }
        out.push_str(&format!("--{boundary}--\r\n"));
    }
    Ok(out.into_bytes())
}

fn body_content(mime_type: &str, body: &str) -> (&'static str, String) {
    if mime_type.starts_with("multipart/")
        && let Some(message) = MessageParser::default().parse(body.as_bytes())
    {
        if let Some(html) = message.body_html(0) {
            return ("text/html", html.into_owned());
        }
        if let Some(text) = message.body_text(0) {
            return ("text/plain", text.into_owned());
        }
    }
    if mime_type.eq_ignore_ascii_case("text/html") {
        ("text/html", body.to_owned())
    } else {
        ("text/plain", body.to_owned())
    }
}

async fn sender_keys(account: &ProtonAccount, email: &str, lane: Lane) -> Vec<String> {
    let Ok(value) = account
        .api
        .get_json("/core/v4/keys/all", &[("Email", email.to_owned())], lane)
        .await
    else {
        return Vec::new();
    };
    value
        .pointer("/Address/Keys")
        .and_then(Value::as_array)
        .map(|keys| {
            keys.iter()
                .filter_map(|key| key.get("PublicKey").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn wrap_base64(bytes: &[u8]) -> String {
    let encoded = STANDARD.encode(bytes);
    let mut out = String::with_capacity(encoded.len() + encoded.len() / 76 * 2);
    for (i, chunk) in encoded.as_bytes().chunks(76).enumerate() {
        if i > 0 {
            out.push_str("\r\n");
        }
        out.push_str(std::str::from_utf8(chunk).expect("base64 is ASCII"));
    }
    out
}

fn sanitize(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(32)
        .collect()
}
