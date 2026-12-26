//! S/MIME signatures (RFC 8551). Only the MIME entity is signed. A detached
//! signature must cover exactly the entity that the reader renders.
use std::borrow::Cow;

use hyperbox_core::contract::model::Smime;
use hyperbox_core::contract::{Error, Result};
use mail_parser::{HeaderName, Message, MimeHeaders, PartType};
use openssl::cms::{CMSOptions, CmsContentInfo};
use openssl::error::ErrorStack;
use openssl::pkcs12::Pkcs12;
use openssl::pkey::{PKey, Private};
use openssl::stack::Stack;
use openssl::x509::store::{X509Store, X509StoreBuilder};
use openssl::x509::verify::{X509VerifyFlags, X509VerifyParam};
use openssl::x509::{X509, X509PurposeId, X509StoreContext};

pub struct Identity {
    key: PKey<Private>,
    cert: X509,
    chain: Option<Stack<X509>>,
}

fn invalid() -> Error {
    Error::Invalid("Check the S/MIME certificate, its password and the sending address.".into())
}

fn store(email: &str, anchor: Option<&X509>) -> std::result::Result<X509Store, ErrorStack> {
    let mut store = X509StoreBuilder::new()?;
    let mut params = X509VerifyParam::new()?;
    params.set_email(email)?;
    params.set_auth_level(2);
    if let Some(cert) = anchor {
        // For our own key only, check purpose, validity and mailbox independent of
        // the recipient's trust policy. Never use this store for incoming mail.
        store.add_cert(cert.clone())?;
        params.set_flags(X509VerifyFlags::PARTIAL_CHAIN)?;
    } else {
        store.set_default_paths()?;
    }
    store.set_param(&params)?;
    store.set_purpose(X509PurposeId::SMIME_SIGN)?;
    Ok(store.build())
}

impl Identity {
    pub fn load(bytes: &[u8], password: &str, email: &str) -> Result<Self> {
        if password.contains('\0') || !crate::is_address(email) {
            return Err(invalid());
        }
        let p12 = Pkcs12::from_der(bytes)
            .and_then(|p| p.parse2(password))
            .map_err(|_| invalid())?;
        let cert = p12.cert.ok_or_else(invalid)?;
        let key = p12.pkey.ok_or_else(invalid)?;
        let check = || -> std::result::Result<bool, ErrorStack> {
            let roots = store(email, Some(&cert))?;
            let empty = Stack::new()?;
            let mut ctx = X509StoreContext::new()?;
            Ok(cert.public_key()?.public_eq(&key)
                && ctx.init(&roots, &cert, &empty, |c| c.verify_cert())?)
        };
        if !check().unwrap_or(false) {
            return Err(invalid());
        }
        Ok(Self {
            key,
            cert,
            chain: p12.ca,
        })
    }

    /// Sign the output of the MIME builder. Transport headers (including Bcc)
    /// stay outside the signed part so submission can remove them.
    pub fn sign(&self, raw: &[u8]) -> Result<Vec<u8>> {
        const MARK: &[u8] = b"\r\nMIME-Version: 1.0\r\n";
        let at = raw
            .windows(MARK.len())
            .position(|w| w == MARK)
            .ok_or_else(invalid)?
            + MARK.len();
        let (headers, entity) = raw.split_at(at);
        let entity = crlf(entity);
        let flags = CMSOptions::DETACHED | CMSOptions::BINARY | CMSOptions::NOSMIMECAP;
        let der = CmsContentInfo::sign(
            Some(&self.cert),
            Some(&self.key),
            self.chain.as_deref(),
            Some(&entity),
            flags,
        )
        .and_then(|cms| cms.to_der())
        .map_err(|_| invalid())?;
        let mut nonce = [0; 18];
        openssl::rand::rand_bytes(&mut nonce).map_err(|_| invalid())?;
        let boundary = format!("=_hb_{}", openssl::base64::encode_block(&nonce));
        let mut out = Vec::with_capacity(raw.len() + der.len() * 2 + 512);
        out.extend_from_slice(headers);
        out.extend_from_slice(format!("Content-Type: multipart/signed;\r\n protocol=\"application/pkcs7-signature\"; micalg=sha-256;\r\n boundary=\"{boundary}\"\r\n\r\n--{boundary}\r\n").as_bytes());
        out.extend_from_slice(&entity);
        out.extend_from_slice(format!("\r\n--{boundary}\r\nContent-Type: application/pkcs7-signature; name=\"smime.p7s\"\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment; filename=\"smime.p7s\"\r\n\r\n").as_bytes());
        for line in openssl::base64::encode_block(&der).as_bytes().chunks(64) {
            out.extend_from_slice(line);
            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        Ok(out)
    }
}

fn crlf(bytes: &[u8]) -> Cow<'_, [u8]> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\n' && (i == 0 || bytes[i - 1] != b'\r') {
            out.extend_from_slice(&bytes[start..i]);
            out.extend_from_slice(b"\r\n");
            start = i + 1;
        }
    }
    if start == 0 {
        return Cow::Borrowed(bytes);
    }
    out.extend_from_slice(&bytes[start..]);
    Cow::Owned(out)
}

pub(crate) struct Signed<'a> {
    pub status: Smime,
    pub entity: Option<Cow<'a, [u8]>>,
}

fn signature(s: &str) -> bool {
    s.eq_ignore_ascii_case("application/pkcs7-signature")
        || s.eq_ignore_ascii_case("application/x-pkcs7-signature")
}

pub(crate) fn inspect<'a>(mail: &'a Message<'a>) -> Option<Signed<'a>> {
    let ct = mail.content_type()?;
    let subtype = ct.subtype()?;
    let invalid = || Signed {
        status: Smime::Invalid,
        entity: None,
    };
    let (der, entity) =
        if subtype.eq_ignore_ascii_case("signed") && ct.ctype().eq_ignore_ascii_case("multipart") {
            if ct.attribute("protocol").is_some_and(|p| !signature(p)) {
                return None;
            }
            let PartType::Multipart(ids) = &mail.parts.first()?.body else {
                return Some(invalid());
            };
            let [content, sig] = ids.as_slice() else {
                return Some(invalid());
            };
            let part = mail.parts.get(*content as usize)?;
            let sig = mail.parts.get(*sig as usize)?;
            if !signature(&super::parse::mime_type(sig)) || sig.is_encoding_problem {
                return Some(invalid());
            }
            let raw = mail
                .raw_message
                .get(part.offset_header as usize..part.offset_end as usize)?;
            (sig.contents(), Some(crlf(raw)))
        } else if (subtype.eq_ignore_ascii_case("pkcs7-mime")
            || subtype.eq_ignore_ascii_case("x-pkcs7-mime"))
            && ct.ctype().eq_ignore_ascii_case("application")
            && ct
                .attribute("smime-type")
                .is_none_or(|v| v.eq_ignore_ascii_case("signed-data"))
        {
            (mail.parts.first()?.contents(), None)
        } else {
            return None;
        };
    let email = mail
        .from()
        .and_then(|f| f.iter().next())
        .and_then(|addr| addr.address.as_deref())
        .unwrap_or_default()
        .trim();
    let unique = crate::is_address(email)
        && mail.header_values(HeaderName::From).count() == 1
        && mail.from().is_some_and(|f| f.iter().count() == 1)
        && mail.header_values(HeaderName::ContentType).count() == 1;
    Some(verify(
        der,
        entity,
        email,
        unique.then(|| store(email, None).ok()).flatten(),
    ))
}

fn verify<'a>(
    der: &[u8],
    entity: Option<Cow<'a, [u8]>>,
    email: &str,
    roots: Option<X509Store>,
) -> Signed<'a> {
    let mut output = Vec::new();
    let mut check = |roots: Option<&X509Store>| {
        let mut cms = CmsContentInfo::from_der(der)?;
        let mut flags = CMSOptions::BINARY;
        if roots.is_none() {
            flags |= CMSOptions::NO_SIGNER_CERT_VERIFY;
        }
        cms.verify(
            None,
            roots.map(|r| r.as_ref()),
            entity.as_deref(),
            Some(&mut output),
            flags,
        )
    };
    let status =
        if crate::is_address(email) && roots.as_ref().is_some_and(|s| check(Some(s)).is_ok()) {
            Smime::Verified(email.to_owned())
        } else if check(None).is_ok() {
            // Integrity alone never earns a verified badge.
            Smime::Untrusted
        } else {
            return Signed {
                status: Smime::Invalid,
                entity,
            };
        };
    if entity.as_deref().is_some_and(|input| input != output) {
        return Signed {
            status: Smime::Invalid,
            entity,
        };
    }
    Signed {
        status,
        entity: Some(Cow::Owned(output)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_core::contract::model::{AccountId, Address, Draft, DraftAttachment};
    use openssl::{
        asn1::Asn1Time,
        hash::MessageDigest,
        rsa::Rsa,
        x509::{
            X509NameBuilder,
            extension::{ExtendedKeyUsage, SubjectAlternativeName},
        },
    };

    fn identity() -> Vec<u8> {
        let mut name = X509NameBuilder::new().unwrap();
        name.append_entry_by_text("CN", "Mail test").unwrap();
        let name = name.build();
        let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
        let mut c = X509::builder().unwrap();
        c.set_version(2).unwrap();
        c.set_subject_name(&name).unwrap();
        c.set_issuer_name(&name).unwrap();
        c.set_pubkey(&key).unwrap();
        c.set_not_before(&Asn1Time::days_from_now(0).unwrap())
            .unwrap();
        c.set_not_after(&Asn1Time::days_from_now(1).unwrap())
            .unwrap();
        let san = SubjectAlternativeName::new()
            .email("alice@example.com")
            .build(&c.x509v3_context(None, None))
            .unwrap();
        c.append_extension(san).unwrap();
        c.append_extension(ExtendedKeyUsage::new().email_protection().build().unwrap())
            .unwrap();
        c.sign(&key, MessageDigest::sha256()).unwrap();
        Pkcs12::builder()
            .pkey(&key)
            .cert(&c.build())
            .build2("test")
            .unwrap()
            .to_der()
            .unwrap()
    }

    #[test]
    fn signed_mail_binds_the_body_and_sender_but_leaves_bcc_outside() {
        let bytes = identity();
        let alice = "alice@example.com";
        let other = "other@example.com";
        assert!(Identity::load(&bytes, "bad", alice).is_err());
        assert!(Identity::load(&bytes, "test", other).is_err());
        let id = Identity::load(&bytes, "test", alice).unwrap();
        let addr = |email: &str| Address {
            name: None,
            email: email.into(),
        };
        let mut draft = Draft {
            from: Some(addr(alice)),
            bcc: vec![addr(other)],
            text: "Hello\nWorld".into(),
            ..Default::default()
        };
        for multipart in [false, true] {
            if multipart {
                draft.html = Some("<p>Hello</p>".into());
                draft.attachments.push(DraftAttachment {
                    name: "sample.bin".into(),
                    mime_type: "application/octet-stream".into(),
                    data: vec![0, 255],
                    content_id: None,
                });
            }
            let raw = crate::build(&draft, 1700000000, "sample@example.com").unwrap();
            let signed = id.sign(&raw).unwrap();
            let parse = |raw: &[u8]| crate::parse(raw, AccountId(1), "test", None).unwrap();
            let (meta, body) = parse(&signed);
            assert_eq!(body.smime.as_deref(), Some(&Smime::Untrusted));
            assert_eq!(body.text, parse(&raw).1.text);
            assert_eq!(body.html, parse(&raw).1.html);
            assert_eq!(meta.attachments.len(), multipart as usize);
            if multipart {
                assert_eq!(
                    crate::part(&signed, &meta.attachments[0].part),
                    Some(vec![0, 255])
                );
            }
            let mail = mail_parser::MessageParser::default()
                .parse(&signed)
                .unwrap();
            let entity = inspect(&mail).unwrap().entity.unwrap();
            assert!(!String::from_utf8_lossy(&entity).contains("Bcc:"));
            let sig = mail.parts.last().unwrap().contents();
            for email in [alice, other] {
                let roots = store(email, Some(&id.cert)).unwrap();
                let status = verify(sig, Some(entity.clone()), email, Some(roots)).status;
                assert_eq!(
                    status,
                    if email == alice {
                        Smime::Verified(alice.into())
                    } else {
                        Smime::Untrusted
                    }
                );
            }
            let mut corrupt = signed.clone();
            let at = signed.windows(5).position(|w| w == b"Hello").unwrap();
            corrupt[at] = b'X';
            assert_eq!(parse(&corrupt).1.smime.as_deref(), Some(&Smime::Invalid));
            let opaque = CmsContentInfo::sign(
                Some(&id.cert),
                Some(&id.key),
                None,
                Some(&entity),
                CMSOptions::BINARY,
            )
            .unwrap()
            .to_der()
            .unwrap();
            let opaque = format!(
                "From: {alice}\r\nContent-Type: application/pkcs7-mime; smime-type=signed-data\r\nContent-Transfer-Encoding: base64\r\n\r\n{}",
                openssl::base64::encode_block(&opaque)
            );
            let (meta, inner) = parse(opaque.as_bytes());
            assert_eq!(inner, body);
            if multipart {
                assert_eq!(
                    crate::part(opaque.as_bytes(), &meta.attachments[0].part),
                    Some(vec![0, 255])
                );
            }
        }
    }
}
