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

pub(crate) async fn send(
    account: &ProtonAccount,
    raw: &[u8],
    thread: Option<&str>,
) -> Result<SentCopy> {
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
    let mut create = create;
    if let Some(parent) = parent_message_id(account, &draft, thread).await? {
        create["ParentID"] = json!(parent);
        create["Action"] = json!(if draft.cc.is_empty() && draft.bcc.is_empty() {
            0u32
        } else {
            1u32
        });
    }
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
            "MIMEType": mime_type,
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

/// The Proton message id that a reply or forward answers: `In-Reply-To` (or the newest
/// `References` id) is an RFC Message-ID (`ExternalID` in Proton), while Proton's draft API
/// wants its own message id for `ParentID` and `Action`.
async fn parent_message_id(
    account: &ProtonAccount,
    draft: &hyperbox_core::contract::model::Draft,
    thread: Option<&str>,
) -> Result<Option<String>> {
    let Some(parent) = draft
        .in_reply_to
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .or_else(|| {
            draft
                .references
                .last()
                .map(String::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
        })
    else {
        return Ok(None);
    };
    let external_id = if parent.starts_with('<') {
        parent.to_owned()
    } else {
        format!("<{parent}>")
    };
    let mut query = vec![
        ("ExternalID", external_id),
        ("PageSize", "1".to_owned()),
    ];
    if let Some(thread) = thread.map(str::trim).filter(|t| !t.is_empty()) {
        query.push(("ConversationID", thread.to_owned()));
    }
    let value = account
        .api
        .get_json("/mail/v4/messages", &query, Lane::Now)
        .await?;
    Ok(value
        .pointer("/Messages/0/ID")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned))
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
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn generate<P: PGPProviderSync>(provider: &P, email: &str, pass: &str) -> (String, String) {
        let key = provider
            .new_key_generator()
            .with_user_id("Test", email)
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
            String::from_utf8(locked).unwrap(),
            String::from_utf8(public).unwrap(),
        )
    }

    async fn account(server: &MockServer) -> ProtonAccount {
        let provider = crate::crypto::provider();
        let (armored, _public) = generate(&provider, "me@example.com", "addr-pass");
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
                addresses: vec![AddressKeys {
                    address_id: "addr1".into(),
                    email: "me@example.com".into(),
                    keys: vec![StoredKey {
                        armored,
                        passphrase: SecretString::from("addr-pass".to_string()),
                    }],
                }],
            },
            email: "me@example.com".into(),
            addresses: vec!["me@example.com".into()],
        }
    }

    fn draft(recipients: &str) -> Vec<u8> {
        format!(
            "From: Me <me@example.com>\r\n{recipients}Subject: Hello\r\n\
MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nBody text\r\n"
        )
        .into_bytes()
    }

    fn ok() -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(json!({ "Code": 1000 }))
    }

    async fn mount_direct_recipient(server: &MockServer, email: &str, public: &str) {
        Mock::given(method("GET"))
            .and(path("/core/v4/keys/all"))
            .and(query_param("Email", email))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000,
                "Address": { "Keys": [{ "PublicKey": public, "Flags": 2, "Primary": 1 }] },
                "Unverified": { "Keys": [] }
            })))
            .mount(server)
            .await;
    }

    #[tokio::test]
    async fn sends_encrypted_packages_and_keeps_the_sent_copy() {
        let server = MockServer::start().await;
        let account = account(&server).await;
        let provider = crate::crypto::provider();
        let (_ada_priv, ada_pub) = generate(&provider, "ada@example.com", "ada-pass");
        let (_bob_priv, bob_pub) = generate(&provider, "bob@example.com", "bob-pass");
        let raw = b"From: Me <me@example.com>\r\n\
To: Ada <ada@example.com>\r\n\
Cc: Bob <bob@example.com>\r\n\
Bcc: Carol <carol@example.com>\r\n\
Subject: Hello\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b1\"\r\n\
\r\n\
--b1\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Body text\r\n\
--b1\r\n\
Content-Type: application/octet-stream; name=\"note.txt\"\r\n\
Content-Disposition: attachment; filename=\"note.txt\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
aGVsbG8=\r\n\
--b1--\r\n"
            .to_vec();
        Mock::given(method("POST"))
            .and(path("/mail/v4/messages"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000, "Message": { "ID": "draft1" }
            })))
            .expect(1)
            .mount(&server)
            .await;
        mount_direct_recipient(&server, "ada@example.com", &ada_pub).await;
        Mock::given(method("GET"))
            .and(path("/core/v4/keys/all"))
            .and(query_param("Email", "bob@example.com"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000,
                "Address": { "Keys": [] },
                "Unverified": { "Keys": [{ "PublicKey": bob_pub, "Flags": 2, "Primary": 1 }] }
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/core/v4/keys/all"))
            .and(query_param("Email", "carol@example.com"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000,
                "Address": { "Keys": [] },
                "Unverified": { "Keys": [] }
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/mail/v4/attachments"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000, "Attachment": { "ID": "att1" }
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/mail/v4/messages/draft1"))
            .respond_with(ok())
            .expect(1)
            .mount(&server)
            .await;

        let sent = send(&account, &raw, None).await.unwrap();
        assert_eq!(sent, SentCopy::ServerKept(Some("draft1".into())));
        let requests = server.received_requests().await.unwrap();
        assert!(
            !requests.iter().any(|r| r.method == reqwest::Method::PUT),
            "no draft cleanup after a sent message"
        );
        let created = requests
            .iter()
            .find(|r| r.url.path() == "/mail/v4/messages")
            .unwrap();
        let created: Value = serde_json::from_slice(&created.body).unwrap();
        let message = &created["Message"];
        assert_eq!(message["Subject"], "Hello");
        assert_eq!(message["Sender"]["Address"], "me@example.com");
        assert_eq!(message["ToList"][0]["Address"], "ada@example.com");
        assert_eq!(message["CCList"][0]["Address"], "bob@example.com");
        assert_eq!(message["BCCList"][0]["Address"], "carol@example.com");
        let body = message["Body"].as_str().unwrap();
        assert!(body.contains("BEGIN PGP MESSAGE"), "{body}");
        assert!(!body.contains("Body text"), "the body is encrypted");

        let submit = requests
            .iter()
            .find(|r| r.url.path() == "/mail/v4/messages/draft1")
            .unwrap();
        let submit: Value = serde_json::from_slice(&submit.body).unwrap();
        assert_eq!(submit["AutoSaveContacts"], 0);
        assert!(submit["ExpirationTime"].is_null());
        let packages = submit["Packages"].as_array().unwrap();
        assert_eq!(packages.len(), 3);
        let types: Vec<i64> = packages
            .iter()
            .map(|p| p["Type"].as_i64().unwrap())
            .collect();
        assert_eq!(types, [1, 8, 4]);
        assert_eq!(packages[0]["Addresses"]["ada@example.com"]["Type"], 1);
        assert_eq!(packages[1]["Addresses"]["bob@example.com"]["Type"], 8);
        assert_eq!(packages[2]["Addresses"]["carol@example.com"]["Type"], 4);
        assert!(
            packages[0]["Addresses"]["ada@example.com"]["AttachmentKeyPackets"]["att1"]
                .as_str()
                .is_some_and(|k| !k.is_empty())
        );
        assert!(
            packages[1]["Addresses"]["bob@example.com"]["AttachmentKeyPackets"]["att1"]
                .as_str()
                .is_some_and(|k| !k.is_empty())
        );
        assert!(
            packages[2]["AttachmentKeys"]["att1"]["Key"]
                .as_str()
                .is_some_and(|k| !k.is_empty())
        );
        assert!(
            packages[2]["BodyKey"]["Key"]
                .as_str()
                .is_some_and(|k| !k.is_empty())
        );
        let upload = requests
            .iter()
            .find(|r| r.url.path() == "/mail/v4/attachments")
            .unwrap();
        let upload = String::from_utf8_lossy(&upload.body);
        assert!(
            upload.contains("name=\"Filename\"") && upload.contains("note.txt"),
            "{upload}"
        );
        assert!(upload.contains("name=\"DataPacket\""), "{upload}");
    }

    #[tokio::test]
    async fn a_refused_send_removes_the_unsent_draft() {
        let server = MockServer::start().await;
        let account = account(&server).await;
        let provider = crate::crypto::provider();
        let (_ada_priv, ada_pub) = generate(&provider, "ada@example.com", "ada-pass");
        let raw = draft("To: Ada <ada@example.com>\r\n");
        Mock::given(method("POST"))
            .and(path("/mail/v4/messages"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000, "Message": { "ID": "draft1" }
            })))
            .mount(&server)
            .await;
        mount_direct_recipient(&server, "ada@example.com", &ada_pub).await;
        Mock::given(method("POST"))
            .and(path("/mail/v4/messages/draft1"))
            .respond_with(ResponseTemplate::new(400).set_body_json(json!({
                "Code": 8000, "Error": "bad package"
            })))
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .and(path("/mail/v4/messages/delete"))
            .respond_with(ok())
            .expect(1)
            .mount(&server)
            .await;

        let err = send(&account, &raw, None).await.unwrap_err();
        assert!(matches!(err, Error::Rejected(_)), "{err:?}");
        let requests = server.received_requests().await.unwrap();
        let delete = requests
            .iter()
            .find(|r| r.url.path() == "/mail/v4/messages/delete")
            .unwrap();
        let body: Value = serde_json::from_slice(&delete.body).unwrap();
        assert_eq!(body, json!({ "IDs": ["draft1"] }));
    }

    #[tokio::test]
    async fn an_unconfirmed_send_keeps_the_draft_and_is_not_retried() {
        let server = MockServer::start().await;
        let account = account(&server).await;
        let provider = crate::crypto::provider();
        let (_ada_priv, ada_pub) = generate(&provider, "ada@example.com", "ada-pass");
        let raw = draft("To: Ada <ada@example.com>\r\n");
        Mock::given(method("POST"))
            .and(path("/mail/v4/messages"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000, "Message": { "ID": "draft1" }
            })))
            .mount(&server)
            .await;
        mount_direct_recipient(&server, "ada@example.com", &ada_pub).await;
        Mock::given(method("POST"))
            .and(path("/mail/v4/messages/draft1"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&server)
            .await;

        let err = send(&account, &raw, None).await.unwrap_err();
        assert_eq!(err, Error::SendUnconfirmed);
        let requests = server.received_requests().await.unwrap();
        assert!(
            !requests
                .iter()
                .any(|r| r.url.path() == "/mail/v4/messages/delete"),
            "an unconfirmed send must keep the draft"
        );
        assert_eq!(
            requests
                .iter()
                .filter(|r| r.url.path() == "/mail/v4/messages/draft1")
                .count(),
            1,
            "a send is never sent twice"
        );
    }

    #[tokio::test]
    async fn a_draft_without_recipients_is_refused_before_any_request() {
        let server = MockServer::start().await;
        let account = account(&server).await;
        let err = send(&account, &draft(""), None).await.unwrap_err();
        assert!(matches!(err, Error::Rejected(_)), "{err:?}");
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_reply_threads_through_the_parent_message() {
        let server = MockServer::start().await;
        let account = account(&server).await;
        let provider = crate::crypto::provider();
        let (_ada_priv, ada_pub) = generate(&provider, "ada@example.com", "ada-pass");
        let raw = b"From: Me <me@example.com>\r\n\
To: Ada <ada@example.com>\r\n\
Subject: Re: Hello\r\n\
In-Reply-To: <parent@example.com>\r\n\
References: <first@example.com> <parent@example.com>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Reply text\r\n"
            .to_vec();
        Mock::given(method("GET"))
            .and(path("/mail/v4/messages"))
            .and(query_param("ExternalID", "<parent@example.com>"))
            .and(query_param("ConversationID", "conv1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000, "Total": 1, "Messages": [{ "ID": "parent-internal" }]
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/mail/v4/messages"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000, "Message": { "ID": "draft1" }
            })))
            .mount(&server)
            .await;
        mount_direct_recipient(&server, "ada@example.com", &ada_pub).await;
        Mock::given(method("POST"))
            .and(path("/mail/v4/messages/draft1"))
            .respond_with(ok())
            .mount(&server)
            .await;

        let sent = send(&account, &raw, Some("conv1")).await.unwrap();
        assert_eq!(sent, SentCopy::ServerKept(Some("draft1".into())));
        let requests = server.received_requests().await.unwrap();
        let created = requests
            .iter()
            .find(|r| r.method == reqwest::Method::POST && r.url.path() == "/mail/v4/messages")
            .unwrap();
        let created: Value = serde_json::from_slice(&created.body).unwrap();
        assert_eq!(created["ParentID"], "parent-internal");
        assert_eq!(created["Action"], 0);
    }

    #[tokio::test]
    async fn pgp_recipients_keep_the_html_mime_type() {
        let server = MockServer::start().await;
        let account = account(&server).await;
        let provider = crate::crypto::provider();
        let (_bob_priv, bob_pub) = generate(&provider, "bob@example.com", "bob-pass");
        let raw = b"From: Me <me@example.com>\r\n\
To: Bob <bob@example.com>\r\n\
Subject: HTML\r\n\
MIME-Version: 1.0\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<p>Hello</p>\r\n"
            .to_vec();
        Mock::given(method("POST"))
            .and(path("/mail/v4/messages"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000, "Message": { "ID": "draft1" }
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/core/v4/keys/all"))
            .and(query_param("Email", "bob@example.com"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "Code": 1000,
                "Address": { "Keys": [] },
                "Unverified": { "Keys": [{ "PublicKey": bob_pub, "Flags": 2, "Primary": 1 }] }
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/mail/v4/messages/draft1"))
            .respond_with(ok())
            .mount(&server)
            .await;

        send(&account, &raw, None).await.unwrap();
        let requests = server.received_requests().await.unwrap();
        let submit = requests
            .iter()
            .find(|r| r.url.path() == "/mail/v4/messages/draft1")
            .unwrap();
        let submit: Value = serde_json::from_slice(&submit.body).unwrap();
        assert_eq!(submit["Packages"][0]["Type"], 8);
        assert_eq!(submit["Packages"][0]["MIMEType"], "text/html");
    }
}
