use super::Result;
use sha2::{Digest, Sha256};

/// The Message-ID of a server copy of a local draft: the prefix, the key, the suffix.
const PREFIX: &str = "hyperbox-draft-";
const SUFFIX: &str = "@hyperbox.invalid";

/// Identity of a local draft in its owner's Drafts folder. Mailbox UIDs and provider
/// draft IDs must be resolved in the live folder before changing an earlier copy.
#[derive(Clone)]
pub struct DraftMirror {
    signing_key: [u8; 32],
    /// A previous network attempt may have succeeded even without an acknowledgement.
    pub attempted: bool,
    pub confirmed: Option<(i64, String)>,
    message_id: String,
    revision: i64,
}

impl DraftMirror {
    pub fn new(key: &str, revision: i64, signing_key: [u8; 32]) -> Result<Self> {
        let valid = key.len() == 36
            && key.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            });
        if !valid || revision < 1 {
            return Err(super::Error::Invalid("Invalid draft identity.".into()));
        }
        Ok(Self {
            attempted: false,
            confirmed: None,
            signing_key,
            message_id: Self::message_id_of(key),
            revision,
        })
    }

    /// The Message-ID (without angle brackets) of the server copies of the local draft `key`.
    pub fn message_id_of(key: &str) -> String {
        format!("{PREFIX}{key}{SUFFIX}")
    }

    /// The local draft key in the Message-ID of a server copy; `None` for any other
    /// Message-ID.
    pub fn key_in(message_id: &str) -> Option<&str> {
        message_id.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)
    }

    pub fn message_id(&self) -> &str {
        &self.message_id
    }
    pub fn revision(&self) -> i64 {
        self.revision
    }
    pub const REVISION_HEADER: &'static str = "X-Hyperbox-Draft-Revision";
    pub const PROOF_HEADER: &'static str = "X-Hyperbox-Draft-Proof";

    /// HEADER searches can match substrings. Only an exact, unique header pair identifies
    /// a revision we wrote. Ambiguous or externally rewritten drafts remain untouched.
    pub fn owned_revision<'a>(
        &self,
        mut ids: impl Iterator<Item = &'a str>,
        mut revisions: impl Iterator<Item = &'a str>,
    ) -> Option<i64> {
        let id = ids.next()?.trim().strip_prefix('<')?.strip_suffix('>')?;
        let revision = revisions.next()?.trim().parse::<i64>().ok()?;
        (id == self.message_id
            && ids.next().is_none()
            && revisions.next().is_none()
            && revision > 0)
            .then_some(revision)
    }
}

impl DraftMirror {
    pub fn known_location(&self, revision: i64, location: &str) -> bool {
        self.confirmed
            .as_ref()
            .is_some_and(|(r, id)| *r == revision && id == location)
    }

    /// Sign the contents with a secret that never leaves the queue. A later revision
    /// can thus recognize an unacknowledged copy without a log of every pending write.
    pub fn sign(&self, raw: &[u8]) -> Vec<u8> {
        use hmac::Mac;
        let signature = self.mac(self.revision, raw).finalize().into_bytes();
        let mut signed = format!("{}: {signature:x}\r\n", Self::PROOF_HEADER).into_bytes();
        signed.extend_from_slice(raw);
        signed
    }

    fn mac(&self, revision: i64, raw: &[u8]) -> hmac::Hmac<Sha256> {
        use hmac::Mac;
        let mut mac = hmac::Hmac::<Sha256>::new_from_slice(&self.signing_key)
            .expect("SHA-256 accepts a 32-byte key");
        mac.update(self.message_id.as_bytes());
        mac.update(&revision.to_be_bytes());
        mac.update(&self.fingerprint(raw));
        mac
    }

    pub fn matches_bytes(&self, revision: i64, bytes: &[u8]) -> bool {
        use hmac::Mac;
        let mut sig = None;
        for line in bytes.split(|b| *b == b'\n') {
            if line.is_empty() || line == b"\r" {
                break;
            }
            let Some(colon) = line.iter().position(|b| *b == b':') else {
                continue;
            };
            if line[..colon].eq_ignore_ascii_case(Self::PROOF_HEADER.as_bytes()) {
                if sig.is_some() {
                    return false;
                }
                sig = Some(line[colon + 1..].trim_ascii());
            }
        }
        let Some(hex) = sig.filter(|h| h.len() == 64 && h.is_ascii()) else {
            return false;
        };
        let mut digest = [0u8; 32];
        for (byte, pair) in digest.iter_mut().zip(hex.as_chunks::<2>().0) {
            let Ok(value) = u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16) else {
                return false;
            };
            *byte = value;
        }
        self.mac(revision, bytes).verify_slice(&digest).is_ok()
    }

    /// Preserve all authored MIME and address headers, including Bcc. Gmail can add
    /// delivery headers or change header order. These do not change the editor content.
    fn fingerprint(&self, bytes: &[u8]) -> Vec<u8> {
        let mut hash = Sha256::new();
        let mut headers = Vec::<Vec<u8>>::new();
        let mut keep = false;
        let mut body = bytes;
        while let Some(end) = body.iter().position(|b| *b == b'\n') {
            let line = body[..end].strip_suffix(b"\r").unwrap_or(&body[..end]);
            body = &body[end + 1..];
            if line.is_empty() {
                break;
            }
            if line.starts_with(b" ") || line.starts_with(b"\t") {
                if keep && let Some(last) = headers.last_mut() {
                    last.push(b' ');
                    last.extend_from_slice(line.trim_ascii());
                }
                continue;
            }
            let Some(colon) = line.iter().position(|b| *b == b':') else {
                keep = false;
                continue;
            };
            let name = line[..colon].to_ascii_lowercase();
            keep = matches!(
                name.as_slice(),
                b"message-id"
                    | b"from"
                    | b"to"
                    | b"cc"
                    | b"bcc"
                    | b"reply-to"
                    | b"date"
                    | b"subject"
                    | b"in-reply-to"
                    | b"references"
                    | b"mime-version"
            ) || name.eq_ignore_ascii_case(Self::REVISION_HEADER.as_bytes())
                || name.starts_with(b"content-");
            if keep {
                let mut header = name;
                header.push(b':');
                header.extend_from_slice(line[colon + 1..].trim_ascii());
                headers.push(header);
            }
        }
        headers.sort();
        for header in headers {
            hash.update((header.len() as u64).to_be_bytes());
            hash.update(header);
        }
        hash.update(0u64.to_be_bytes());
        hash.update(body);
        hash.finalize().to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::DraftMirror;

    const KEY: &str = "01234567-89ab-4cde-8fab-0123456789ab";

    /// A copy as the sync writes it: the revision header, the MIME, then the proof.
    fn copy(draft: &DraftMirror) -> Vec<u8> {
        let raw = format!(
            "{}: {}\r\nMessage-ID: <{}>\r\nSubject: Plans\r\n\r\nHello",
            DraftMirror::REVISION_HEADER,
            draft.revision(),
            draft.message_id()
        );
        draft.sign(raw.as_bytes())
    }

    #[test]
    fn a_copy_has_the_draft_names_and_its_proof() {
        let draft = DraftMirror::new(KEY, 2, [5; 32]).unwrap();
        assert_eq!(
            draft.message_id(),
            format!("hyperbox-draft-{KEY}@hyperbox.invalid")
        );
        assert_eq!(DraftMirror::key_in(draft.message_id()), Some(KEY));
        let bytes = copy(&draft);
        assert!(bytes.starts_with(b"X-Hyperbox-Draft-Proof: "));
        assert!(draft.matches_bytes(2, &bytes));
        // Another draft's signing key proves nothing.
        let other = DraftMirror::new(KEY, 2, [6; 32]).unwrap();
        assert!(!other.matches_bytes(2, &bytes));
    }

    /// The revision header is part of the proof: a copy whose revision was changed fails.
    #[test]
    fn a_changed_revision_header_breaks_the_proof() {
        let draft = DraftMirror::new(KEY, 2, [5; 32]).unwrap();
        let bytes = copy(&draft);
        let changed = String::from_utf8(bytes)
            .unwrap()
            .replace("Revision: 2", "Revision: 3");
        assert!(!draft.matches_bytes(2, changed.as_bytes()));
    }
}
