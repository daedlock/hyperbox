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
    let reply_to = if msg.reply_tos.is_empty() {
        msg.reply_to.clone().into_iter().collect()
    } else {
        msg.reply_tos.clone()
    };
    let headers = raw::headers(&msg.meta, &reply_to);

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
    let (decrypted, verdict) = if msg.body.is_empty() {
        (String::new(), crate::crypto::Verdict::Unsigned)
    } else {
        crate::crypto::decrypt_body(&provider, addr, &sender_pubs, &msg.body)
            .map_err(|_| Error::Invalid("The Proton message body could not be decrypted.".into()))?
    };
    check_signature(verdict)?;
    let (content_type, body) = body_content(&msg.mime_type, &decrypted);

    let mut attachments: Vec<(&Attachment, Vec<u8>)> = Vec::new();
    for attachment in &msg.attachments {
        let key_packets = attachment
            .key_packets
            .as_deref()
            .filter(|k| !k.trim().is_empty())
            .ok_or_else(|| Error::Invalid("A Proton attachment has no decryption key.".into()))?;
        if attachment.id.is_empty() {
            return Err(Error::Invalid(
                "A Proton attachment has no server id.".into(),
            ));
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
        let bytes = crate::crypto::decrypt_attachment(&provider, addr, key_packets, &data_packet)
            .map_err(|_| {
            Error::Invalid("A Proton attachment could not be decrypted.".into())
        })?;
        attachments.push((attachment, bytes));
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

fn check_signature(verdict: crate::crypto::Verdict) -> Result<()> {
    if verdict == crate::crypto::Verdict::Invalid {
        return Err(Error::Invalid(
            "The Proton message signature is not valid.".into(),
        ));
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Api, DEFAULT_BASE_URL};
    use crate::auth::ProtonSecret;
    use crate::crypto::keys::{AddressKeys, KeyStore, StoredKey};
    use proton_crypto::crypto::{
        DataEncoding, KeyGenerator, KeyGeneratorAlgorithm, KeyGeneratorSync, PGPProviderSync,
    };
    use secrecy::SecretString;
    use serde_json::json;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn address_keys<P: PGPProviderSync>(
        provider: &P,
        email: &str,
        pass: &str,
    ) -> (AddressKeys, String) {
        let key = provider
            .new_key_generator()
            .with_user_id("Me", email)
            .with_algorithm(KeyGeneratorAlgorithm::ECC)
            .generate()
            .unwrap();
        let locked = provider
            .private_key_export(&key, pass, DataEncoding::Armor)
            .unwrap()
            .as_ref()
            .to_vec();
        let public = provider.private_key_to_public_key(&key).unwrap();
        let public = provider
            .public_key_export(&public, DataEncoding::Armor)
            .unwrap()
            .as_ref()
            .to_vec();
        (
            AddressKeys {
                address_id: "addr1".into(),
                email: email.into(),
                keys: vec![StoredKey {
                    armored: String::from_utf8(locked).unwrap(),
                    passphrase: SecretString::from(pass.to_string()),
                }],
            },
            String::from_utf8(public).unwrap(),
        )
    }

    async fn account(server: &MockServer, keys: AddressKeys) -> ProtonAccount {
        let api = Api::new(
            ProtonSecret::new(
                DEFAULT_BASE_URL,
                "uid".into(),
                "access".into(),
                "refresh".into(),
                String::new(),
            ),
            None,
            Some(reqwest::Url::parse(&server.uri()).unwrap()),
        )
        .unwrap();
        ProtonAccount {
            api,
            keys: KeyStore {
                addresses: vec![keys],
            },
            email: "me@example.com".into(),
            addresses: vec!["me@example.com".into()],
        }
    }

    #[tokio::test]
    async fn decrypts_a_signed_body_and_its_attachment() {
        let server = MockServer::start().await;
        let provider = crate::crypto::provider();
        let (addr, public) = address_keys(&provider, "me@example.com", "addr-pass");
        let body =
            crate::crypto::encrypt_self_draft(&provider, &addr, "Hello from Proton").unwrap();
        let attachment =
            crate::crypto::encrypt_attachment(&provider, &addr, b"attachment bytes").unwrap();
        Mock::given(method("GET"))
            .and(path("/core/v4/keys/all"))
            .and(query_param("Email", "me@example.com"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000,
                "Address": { "Keys": [{ "PublicKey": public, "Flags": 2, "Primary": 1 }] }
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/mail/v4/attachments/att1"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(attachment.data_packet.clone()))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/mail/v4/attachments/att2"))
            .respond_with(
                ResponseTemplate::new(200).set_body_bytes(b"not the encrypted packet".to_vec()),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/mail/v4/messages/m1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000,
                "Message": {
                    "ID": "m1",
                    "ConversationID": "c1",
                    "Subject": "Hello",
                    "Unread": 1,
                    "Sender": { "Name": "Me", "Address": "me@example.com" },
                    "ToList": [{ "Name": "Ada", "Address": "ada@example.com" }],
                    "Time": 1_700_000_000,
                    "Size": 128,
                    "AddressID": "addr1",
                    "LabelIDs": ["0"],
                    "ReplyTo": { "Name": "Doe, John", "Address": "reply@example.com" },
                    "MIMEType": "text/plain",
                    "Body": body,
                    "Attachments": [{
                        "ID": "att1",
                        "Name": "note.txt",
                        "Size": 16,
                        "KeyPackets": STANDARD.encode(&attachment.key_packet),
                        "MIMEType": "text/plain",
                        "Disposition": "attachment"
                    }]
                }
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/mail/v4/messages/bad"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000,
                "Message": {
                    "ID": "bad",
                    "AddressID": "addr1",
                    "Sender": { "Name": "Me", "Address": "me@example.com" },
                    "Body": "not a PGP message"
                }
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/mail/v4/messages/badatt"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000,
                "Message": {
                    "ID": "badatt",
                    "AddressID": "addr1",
                    "Sender": { "Name": "Me", "Address": "me@example.com" },
                    "MIMEType": "text/plain",
                    "Body": body,
                    "Attachments": [{
                        "ID": "att2",
                        "Name": "broken.txt",
                        "KeyPackets": STANDARD.encode(&attachment.key_packet),
                        "MIMEType": "text/plain"
                    }]
                }
            })))
            .mount(&server)
            .await;

        let account = account(&server, addr).await;
        let raw = raw_message(&account, "m1", Lane::Now).await.unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(text.contains("From: Me <me@example.com>"), "{text}");
        assert!(
            text.contains("Reply-To: \"Doe, John\" <reply@example.com>\r\n"),
            "{text}"
        );
        assert!(text.contains("Subject: Hello"), "{text}");
        assert!(text.contains("Hello from Proton"), "{text}");
        assert!(text.contains("filename=\"note.txt\""), "{text}");
        assert!(
            text.contains(&STANDARD.encode(b"attachment bytes")),
            "{text}"
        );
        assert_eq!(
            hyperbox_mime::part(&raw, "2"),
            Some(b"attachment bytes".to_vec())
        );

        let err = raw_message(&account, "bad", Lane::Now).await.unwrap_err();
        assert!(matches!(err, Error::Invalid(_)), "{err:?}");
        let err = raw_message(&account, "badatt", Lane::Now)
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::Invalid(ref text) if text.contains("attachment")),
            "{err:?}"
        );
    }

    #[test]
    fn an_invalid_signature_stops_the_message() {
        for verdict in [
            crate::crypto::Verdict::Verified,
            crate::crypto::Verdict::Unsigned,
            crate::crypto::Verdict::Unverified,
        ] {
            assert!(check_signature(verdict).is_ok(), "{verdict:?}");
        }
        let err = check_signature(crate::crypto::Verdict::Invalid).unwrap_err();
        assert!(
            matches!(err, Error::Invalid(ref text) if text.contains("signature")),
            "{err:?}"
        );
    }
}
