//! Sending: parse the Outbox RFC 5322 message, create a self-encrypted Proton draft, upload
//! encrypted attachments, encrypt the body for each recipient and submit the packages.
//!
//! Proton keeps the Sent copy; the submission returns [`SentCopy::ServerKept`] with the
//! message id.

use std::collections::HashSet;

use crate::crypto::SessionKeyMaterial;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hyperbox_core::contract::source::SentCopy;
use hyperbox_core::contract::{Error, Result};
use hyperbox_mime::parse_draft;
use hyperbox_net::Lane;
use proton_crypto::crypto::PGPProviderSync;
use serde_json::{Map, Value, json};

use crate::api::{Api, Body};
use crate::auth::ProtonAccount;

const BOUNDARY: &str = "----hyperboxProtonBoundary7MA4YWxkTrZu0gW";

struct Uploaded {
    id: String,
    material: SessionKeyMaterial,
}

pub(crate) async fn send(account: &ProtonAccount, raw: &[u8]) -> Result<SentCopy> {
    let draft = parse_draft(raw)?;
    if draft.to.is_empty() && draft.cc.is_empty() && draft.bcc.is_empty() {
        return Err(Error::Rejected("The message has no recipients.".into()));
    }
    let from = draft
        .from
        .as_ref()
        .map(|a| a.email.clone())
        .unwrap_or_else(|| account.email.clone());
    let addr = account
        .keys
        .address_for_email(&from)
        .ok_or_else(|| Error::Rejected("This account cannot send from that address.".into()))?;
    let from_name = draft
        .from
        .as_ref()
        .and_then(|a| a.name.clone())
        .unwrap_or_default();
    let html = draft.html.as_deref().filter(|h| !h.trim().is_empty());
    let (mime_type, body) = match html {
        Some(html) => ("text/html", html.to_owned()),
        None => ("text/plain", draft.text.clone()),
    };
    let provider = crate::crypto::provider();

    let armored = crate::crypto::encrypt_self_draft(&provider, addr, &body)
        .map_err(|_| Error::Rejected("Hyperbox could not encrypt this message.".into()))?;
    let create = json!({
        "Message": {
            "ToList": recipients(&draft.to),
            "CCList": recipients(&draft.cc),
            "BCCList": recipients(&draft.bcc),
            "Subject": draft.subject.clone(),
            "Sender": { "Address": addr.email.clone(), "Name": from_name },
            "Body": armored,
            "MIMEType": mime_type,
        }
    });
    let created = account
        .api
        .post_json("/mail/v4/messages", create, Lane::Now)
        .await?;
    let message_id = created
        .pointer("/Message/ID")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| Error::Server {
            message: "Proton did not name the draft it made.".into(),
            retry_after: None,
        })?
        .to_owned();

    match finish(
        account,
        &provider,
        addr,
        &message_id,
        mime_type,
        &body,
        &draft,
    )
    .await
    {
        Ok(()) => Ok(SentCopy::ServerKept(Some(message_id))),
        Err(Error::SendUnconfirmed) => Err(Error::SendUnconfirmed),
        Err(e) => {
            let _ = account
                .api
                .put_json(
                    "/mail/v4/messages/delete",
                    json!({ "IDs": [message_id] }),
                    Lane::Now,
                )
                .await;
            Err(e)
        }
    }
}

async fn finish<P: PGPProviderSync>(
    account: &ProtonAccount,
    provider: &P,
    addr: &crate::crypto::keys::AddressKeys,
    message_id: &str,
    mime_type: &str,
    body: &str,
    draft: &hyperbox_core::contract::model::Draft,
) -> Result<()> {
    let mut uploaded: Vec<Uploaded> = Vec::new();
    for file in &draft.attachments {
        let up = crate::crypto::encrypt_attachment(provider, addr, &file.data)
            .map_err(|_| Error::Rejected("Hyperbox could not encrypt an attachment.".into()))?;
        let id = upload_attachment(
            &account.api,
            &file.name,
            message_id,
            file.content_id.as_deref().unwrap_or(""),
            &file.mime_type,
            &up.key_packet,
            &up.data_packet,
            &up.signature,
        )
        .await?;
        uploaded.push(Uploaded {
            id,
            material: up.material,
        });
    }

    let (material, data_packet) = crate::crypto::encrypt_for_transport(provider, addr, body)
        .map_err(|_| Error::Rejected("Hyperbox could not encrypt this message.".into()))?;
    let algo = crate::crypto::algo_name(material.algo);
    let to: Vec<String> = draft.to.iter().map(|a| a.email.clone()).collect();
    let cc: Vec<String> = draft.cc.iter().map(|a| a.email.clone()).collect();
    let bcc: Vec<String> = draft.bcc.iter().map(|a| a.email.clone()).collect();
    let recipients = dedupe(&[&to, &cc, &bcc]);

    let entry_for = |pubkey: &str, pkg_type: i64| -> Result<Value> {
        let bkp = crate::crypto::wrap_session_key(provider, pubkey, &material)
            .map_err(|_| Error::Rejected("Hyperbox could not encrypt for a recipient.".into()))?;
        let mut entry = json!({
            "Type": pkg_type,
            "BodyKeyPacket": STANDARD.encode(&bkp),
            "Signature": 0,
        });
        if !uploaded.is_empty() {
            let mut akp = Map::new();
            for u in &uploaded {
                let packet = crate::crypto::wrap_session_key(provider, pubkey, &u.material)
                    .map_err(|_| {
                        Error::Rejected("Hyperbox could not encrypt an attachment key.".into())
                    })?;
                akp.insert(u.id.clone(), json!(STANDARD.encode(packet)));
            }
            entry["AttachmentKeyPackets"] = Value::Object(akp);
        }
        Ok(entry)
    };

    let mut internal_addrs = Map::new();
    let mut pgp_addrs = Map::new();
    let mut external_addrs = Map::new();
    for email in &recipients {
        let keys = recipient_keys(&account.api, email).await?;
        if let Some(key) = keys.verified {
            internal_addrs.insert(email.clone(), entry_for(&key, 1)?);
        } else if let Some(key) = keys.unverified {
            pgp_addrs.insert(email.clone(), entry_for(&key, 8)?);
        } else {
            external_addrs.insert(email.clone(), json!({ "Type": 4, "Signature": 0 }));
        }
    }

    let mut packages: Vec<Value> = Vec::new();
    if !internal_addrs.is_empty() {
        let body_kp = crate::crypto::wrap_session_key_to_self(provider, addr, &material)
            .map_err(|_| Error::Rejected("Hyperbox could not encrypt this message.".into()))?;
        packages.push(json!({
            "Addresses": Value::Object(internal_addrs),
            "MIMEType": mime_type,
            "Type": 1,
            "Body": STANDARD.encode(&data_packet),
            "BodyKeyPacket": STANDARD.encode(&body_kp),
        }));
    }
    if !pgp_addrs.is_empty() {
        let body_kp = crate::crypto::wrap_session_key_to_self(provider, addr, &material)
            .map_err(|_| Error::Rejected("Hyperbox could not encrypt this message.".into()))?;
        packages.push(json!({
            "Addresses": Value::Object(pgp_addrs),
            "MIMEType": "text/plain",
            "Type": 8,
            "Body": STANDARD.encode(&data_packet),
            "BodyKeyPacket": STANDARD.encode(&body_kp),
        }));
    }
    if !external_addrs.is_empty() {
        let mut pkg = json!({
            "Addresses": Value::Object(external_addrs),
            "MIMEType": mime_type,
            "Type": 4,
            "Body": STANDARD.encode(&data_packet),
            "BodyKey": { "Key": STANDARD.encode(&material.key), "Algorithm": algo },
        });
        if !uploaded.is_empty() {
            let mut ak = Map::new();
            for u in &uploaded {
                ak.insert(
                    u.id.clone(),
                    json!({
                        "Key": STANDARD.encode(&u.material.key),
                        "Algorithm": crate::crypto::algo_name(u.material.algo)
                    }),
                );
            }
            pkg["AttachmentKeys"] = Value::Object(ak);
        }
        packages.push(pkg);
    }
    if packages.is_empty() {
        return Err(Error::Rejected(
            "The message has no deliverable recipients.".into(),
        ));
    }
    let send = json!({
        "ExpirationTime": Value::Null,
        "AutoSaveContacts": 0,
        "Packages": packages,
    });
    account
        .api
        .post_send(&format!("/mail/v4/messages/{message_id}"), send)
        .await?;
    Ok(())
}

fn recipients(list: &[hyperbox_core::contract::model::Address]) -> Value {
    Value::Array(
        list.iter()
            .map(|a| {
                json!({
                    "Address": a.email,
                    "Name": a.name.clone().unwrap_or_default(),
                })
            })
            .collect(),
    )
}

fn dedupe(lists: &[&[String]]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for list in lists {
        for e in *list {
            let key = e.to_ascii_lowercase();
            if seen.insert(key) {
                out.push(e.clone());
            }
        }
    }
    out
}

struct RecipientKeys {
    verified: Option<String>,
    unverified: Option<String>,
}

async fn recipient_keys(api: &Api, email: &str) -> Result<RecipientKeys> {
    let value = api
        .get_json(
            "/core/v4/keys/all",
            &[("Email", email.to_owned())],
            Lane::Now,
        )
        .await?;
    Ok(RecipientKeys {
        verified: pick(value.pointer("/Address/Keys")),
        unverified: pick(value.pointer("/Unverified/Keys")),
    })
}

fn pick(keys: Option<&Value>) -> Option<String> {
    let keys = keys?.as_array()?;
    let capable = |key: &&Value| {
        key.get("Flags").and_then(Value::as_u64).unwrap_or(0) & 2 != 0
            && key
                .get("PublicKey")
                .and_then(Value::as_str)
                .is_some_and(|k| !k.trim().is_empty())
    };
    keys.iter()
        .find(|key| capable(key) && key.get("Primary").and_then(Value::as_u64) == Some(1))
        .or_else(|| keys.iter().find(capable))
        .and_then(|key| key.get("PublicKey").and_then(Value::as_str))
        .map(str::to_owned)
}

#[allow(clippy::too_many_arguments)]
async fn upload_attachment(
    api: &Api,
    filename: &str,
    message_id: &str,
    content_id: &str,
    mime_type: &str,
    key_packets: &[u8],
    data_packet: &[u8],
    signature: &[u8],
) -> Result<String> {
    let mut body = Vec::new();
    for (name, value) in [
        ("Filename", filename.as_bytes().to_vec()),
        ("MessageID", message_id.as_bytes().to_vec()),
        ("ContentID", content_id.as_bytes().to_vec()),
        ("MIMEType", mime_type.as_bytes().to_vec()),
    ] {
        body.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(&value);
        body.push(b'\r');
        body.push(b'\n');
    }
    for (name, data) in [
        ("KeyPackets", key_packets),
        ("DataPacket", data_packet),
        ("Signature", signature),
    ] {
        body.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"{name}\"; filename=\"blob\"\r\n\
                 Content-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(data);
        body.push(b'\r');
        body.push(b'\n');
    }
    body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    let content_type = format!("multipart/form-data; boundary={BOUNDARY}");
    let value = api
        .post_body(
            "/mail/v4/attachments",
            Body::Raw {
                bytes: body,
                content_type,
            },
            Lane::Now,
        )
        .await?;
    value
        .pointer("/Attachment/ID")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| Error::Server {
            message: "Proton did not name the attachment it took.".into(),
            retry_after: None,
        })
}
