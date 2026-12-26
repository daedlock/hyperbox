// Adapted from protonmail-rs (https://github.com/filippofinke/protonmail-rs).
// MIT License, Copyright (c) 2026 Filippo Finke.

//! Message body + attachment encryption/decryption.

use super::keys::AddressKeys;
use crate::crypto::err::{Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use proton_crypto::crypto::{
    DataEncoding, Decryptor, DecryptorSync, Encryptor, EncryptorSync, PGPMessage, PGPProviderSync,
    SessionKeyAlgorithm, Signer, SignerSync, VerificationError, VerifiedData,
};
use zeroize::Zeroizing;

/// Signature verification verdict for a decrypted message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    /// A valid signature was verified against the provided sender keys.
    Verified,
    /// The message carried no signature.
    Unsigned,
    /// Signature presence could not be checked (no verification keys supplied).
    Unverified,
    /// A signature was present but failed verification.
    Invalid,
}

/// A serialized session key (exported bytes + algorithm) so it can survive
/// between the encrypt step and per-recipient wrapping.
#[derive(Clone)]
pub struct SessionKeyMaterial {
    /// Raw session-key bytes (zeroized on drop).
    pub key: Zeroizing<Vec<u8>>,
    /// The session key's symmetric algorithm.
    pub algo: SessionKeyAlgorithm,
}

/// Result of encrypting an outbound attachment.
pub struct UploadedAttachment {
    /// Key packet wrapped to the sender's own address key.
    pub key_packet: Vec<u8>,
    /// Symmetric data packet.
    pub data_packet: Vec<u8>,
    /// Detached signature over the plaintext (binary).
    pub signature: Vec<u8>,
    /// Session key material (to re-wrap per recipient at send time).
    pub material: SessionKeyMaterial,
}

fn import_privs<P: PGPProviderSync>(
    provider: &P,
    addr: &AddressKeys,
) -> Result<Vec<P::PrivateKey>> {
    let mut out = Vec::new();
    for k in &addr.keys {
        use secrecy::ExposeSecret;
        if let Ok(pk) = provider.private_key_import(
            k.armored.as_bytes(),
            k.passphrase.expose_secret().as_bytes(),
            DataEncoding::Armor,
        ) {
            out.push(pk);
        }
    }
    if out.is_empty() {
        return Err(Error::Crypto("no usable private key for address".into()));
    }
    Ok(out)
}

/// Decrypt a message body; signature failures are non-fatal (returned as a verdict).
pub fn decrypt_body<P: PGPProviderSync>(
    provider: &P,
    addr: &AddressKeys,
    verify_pubs_armored: &[String],
    armored_body: &str,
) -> Result<(String, Verdict)> {
    let privs = import_privs(provider, addr)?;
    let pubs: Vec<P::PublicKey> = verify_pubs_armored
        .iter()
        .filter_map(|a| {
            provider
                .public_key_import(a.as_bytes(), DataEncoding::Armor)
                .ok()
        })
        .collect();

    let mut dec = provider.new_decryptor().with_decryption_keys(privs.iter());
    let have_verifier = !pubs.is_empty();
    if have_verifier {
        dec = dec.with_verification_keys(pubs.iter());
    }
    let verified = dec
        .decrypt(armored_body.as_bytes(), DataEncoding::Armor)
        .map_err(|e| Error::Crypto(format!("body decrypt failed: {e}")))?;

    let verdict = if !have_verifier {
        Verdict::Unverified
    } else {
        match verified.verification_result() {
            Ok(_) => Verdict::Verified,
            Err(VerificationError::NotSigned(_)) => Verdict::Unsigned,
            Err(VerificationError::NoVerifier(_)) => Verdict::Unverified,
            Err(_) => Verdict::Invalid,
        }
    };
    let body = String::from_utf8_lossy(verified.as_bytes()).into_owned();
    Ok((body, verdict))
}

/// Decrypt an attachment: recover the session key from its key packet, then
/// symmetric-decrypt the data packet.
pub fn decrypt_attachment<P: PGPProviderSync>(
    provider: &P,
    addr: &AddressKeys,
    key_packets_b64: &str,
    data_packet: &[u8],
) -> Result<Vec<u8>> {
    let privs = import_privs(provider, addr)?;
    let kp = STANDARD
        .decode(key_packets_b64)
        .map_err(|e| Error::Crypto(format!("bad attachment key packet: {e}")))?;
    let sk = provider
        .new_decryptor()
        .with_decryption_keys(privs.iter())
        .decrypt_session_key(&kp)
        .map_err(|e| Error::Crypto(format!("attachment session key decrypt failed: {e}")))?;
    let out = provider
        .new_decryptor()
        .with_session_key(sk)
        .decrypt(data_packet, DataEncoding::Bytes)
        .map_err(|e| Error::Crypto(format!("attachment data decrypt failed: {e}")))?;
    Ok(out.as_bytes().to_vec())
}

/// Encrypt + sign a draft body to the sender's own address key (armored).
pub fn encrypt_self_draft<P: PGPProviderSync>(
    provider: &P,
    addr: &AddressKeys,
    body: &str,
) -> Result<String> {
    let privs = import_privs(provider, addr)?;
    let pubk = provider
        .private_key_to_public_key(&privs[0])
        .map_err(|e| Error::Crypto(format!("derive pubkey: {e}")))?;
    let msg = provider
        .new_encryptor()
        .with_encryption_key(&pubk)
        .with_signing_key(&privs[0])
        .with_utf8()
        .encrypt(body.as_bytes())
        .map_err(|e| Error::Crypto(format!("draft encrypt failed: {e}")))?;
    let armored = msg
        .armor()
        .map_err(|e| Error::Crypto(format!("armor failed: {e}")))?;
    String::from_utf8(armored).map_err(|e| Error::Crypto(format!("armor utf8: {e}")))
}

/// Encrypt a body for transport with a fresh session key (data packet only,
/// signed by the sender). Returns the session-key material + the data packet.
pub fn encrypt_for_transport<P: PGPProviderSync>(
    provider: &P,
    addr: &AddressKeys,
    body: &str,
) -> Result<(SessionKeyMaterial, Vec<u8>)> {
    let privs = import_privs(provider, addr)?;
    let sk = provider
        .session_key_generate(SessionKeyAlgorithm::Aes256)
        .map_err(|e| Error::Crypto(format!("session key gen: {e}")))?;
    let material = {
        let (bytes, algo) = provider
            .session_key_export(&sk)
            .map_err(|e| Error::Crypto(format!("sk export: {e}")))?;
        SessionKeyMaterial {
            key: Zeroizing::new(bytes.as_ref().to_vec()),
            algo,
        }
    };
    let data_packet = provider
        .new_encryptor()
        .with_session_key(sk)
        .with_signing_key(&privs[0])
        .with_utf8()
        .encrypt_raw(body.as_bytes(), DataEncoding::Bytes)
        .map_err(|e| Error::Crypto(format!("transport body encrypt failed: {e}")))?;
    Ok((material, data_packet))
}

/// Encrypt an outbound attachment (data packet + key packet to self + detached sig).
pub fn encrypt_attachment<P: PGPProviderSync>(
    provider: &P,
    addr: &AddressKeys,
    bytes: &[u8],
) -> Result<UploadedAttachment> {
    let privs = import_privs(provider, addr)?;
    let selfpub = provider
        .private_key_to_public_key(&privs[0])
        .map_err(|e| Error::Crypto(format!("derive pubkey: {e}")))?;
    let sk = provider
        .session_key_generate(SessionKeyAlgorithm::Aes256)
        .map_err(|e| Error::Crypto(format!("session key gen: {e}")))?;
    let material = {
        let (skb, algo) = provider
            .session_key_export(&sk)
            .map_err(|e| Error::Crypto(format!("sk export: {e}")))?;
        SessionKeyMaterial {
            key: Zeroizing::new(skb.as_ref().to_vec()),
            algo,
        }
    };
    let data_packet = provider
        .new_encryptor()
        .with_session_key(sk)
        .encrypt_raw(bytes, DataEncoding::Bytes)
        .map_err(|e| Error::Crypto(format!("attachment encrypt failed: {e}")))?;
    let signature = provider
        .new_signer()
        .with_signing_key(&privs[0])
        .sign_detached(bytes, DataEncoding::Bytes)
        .map_err(|e| Error::Crypto(format!("attachment sign failed: {e}")))?;
    let key_packet = {
        let imported = provider
            .session_key_import(&material.key, material.algo)
            .map_err(|e| Error::Crypto(format!("sk import: {e}")))?;
        provider
            .new_encryptor()
            .with_encryption_key(&selfpub)
            .encrypt_session_key(&imported)
            .map_err(|e| Error::Crypto(format!("wrap attachment sk: {e}")))?
    };
    Ok(UploadedAttachment {
        key_packet,
        data_packet,
        signature,
        material,
    })
}

/// Wrap a session key to a recipient's armored public key (→ a key packet).
pub fn wrap_session_key<P: PGPProviderSync>(
    provider: &P,
    recipient_pub_armored: &str,
    mat: &SessionKeyMaterial,
) -> Result<Vec<u8>> {
    let sk = provider
        .session_key_import(&mat.key, mat.algo)
        .map_err(|e| Error::Crypto(format!("sk import: {e}")))?;
    let pubk = provider
        .public_key_import(recipient_pub_armored.as_bytes(), DataEncoding::Armor)
        .map_err(|e| Error::Crypto(format!("recipient pubkey import: {e}")))?;
    provider
        .new_encryptor()
        .with_encryption_key(&pubk)
        .encrypt_session_key(&sk)
        .map_err(|e| Error::Crypto(format!("wrap session key: {e}")))
}

/// Wrap a session key to the sender's own address key (→ the body key packet).
pub fn wrap_session_key_to_self<P: PGPProviderSync>(
    provider: &P,
    addr: &AddressKeys,
    mat: &SessionKeyMaterial,
) -> Result<Vec<u8>> {
    let privs = import_privs(provider, addr)?;
    let selfpub = provider
        .private_key_to_public_key(&privs[0])
        .map_err(|e| Error::Crypto(format!("derive pubkey: {e}")))?;
    let sk = provider
        .session_key_import(&mat.key, mat.algo)
        .map_err(|e| Error::Crypto(format!("sk import: {e}")))?;
    provider
        .new_encryptor()
        .with_encryption_key(&selfpub)
        .encrypt_session_key(&sk)
        .map_err(|e| Error::Crypto(format!("wrap session key to self: {e}")))
}

/// Map a session-key algorithm to its API string.
pub fn algo_name(algo: SessionKeyAlgorithm) -> &'static str {
    match algo {
        SessionKeyAlgorithm::Aes256 => "aes256",
        SessionKeyAlgorithm::Aes128 => "aes128",
        _ => "aes256",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::keys::{AddressKeys, StoredKey};
    use proton_crypto::crypto::{
        AccessKeyInfo, KeyGenerator, KeyGeneratorAlgorithm, KeyGeneratorSync, PGPProviderSync,
    };
    use secrecy::SecretString;

    /// Generate a fresh address key; return (AddressKeys, its armored public key).
    fn make_address<P: PGPProviderSync>(provider: &P, email: &str) -> (AddressKeys, String) {
        let pass = "test-passphrase";
        let priv_key = provider
            .new_key_generator()
            .with_user_id("Test", email)
            .with_algorithm(KeyGeneratorAlgorithm::ECC)
            .generate()
            .unwrap();
        let locked = provider
            .private_key_export(&priv_key, pass, DataEncoding::Armor)
            .unwrap()
            .as_ref()
            .to_vec();
        let armored = String::from_utf8(locked).unwrap();
        let pubk = provider.private_key_to_public_key(&priv_key).unwrap();
        let pub_armored = String::from_utf8(
            provider
                .public_key_export(&pubk, DataEncoding::Armor)
                .unwrap()
                .as_ref()
                .to_vec(),
        )
        .unwrap();
        let _ = pubk.key_id();
        let ak = AddressKeys {
            address_id: "addr1".into(),
            email: email.into(),
            keys: vec![StoredKey {
                armored,
                passphrase: SecretString::from(pass.to_string()),
            }],
        };
        (ak, pub_armored)
    }

    #[test]
    fn self_draft_roundtrip_verifies() {
        let provider = proton_crypto::new_pgp_provider();
        let (addr, pub_armored) = make_address(&provider, "me@example.com");
        let armored = encrypt_self_draft(&provider, &addr, "hello body").unwrap();
        let (body, verdict) = decrypt_body(&provider, &addr, &[pub_armored], &armored).unwrap();
        assert_eq!(body, "hello body");
        assert_eq!(verdict, Verdict::Verified);
    }

    #[test]
    fn unverified_when_no_sender_key() {
        let provider = proton_crypto::new_pgp_provider();
        let (addr, _pub) = make_address(&provider, "me@example.com");
        let armored = encrypt_self_draft(&provider, &addr, "secret").unwrap();
        let (body, verdict) = decrypt_body(&provider, &addr, &[], &armored).unwrap();
        assert_eq!(body, "secret");
        assert_eq!(verdict, Verdict::Unverified);
    }

    #[test]
    fn attachment_roundtrip() {
        let provider = proton_crypto::new_pgp_provider();
        let (addr, _pub) = make_address(&provider, "me@example.com");
        let data = b"attachment payload bytes";
        let up = encrypt_attachment(&provider, &addr, data).unwrap();
        let kp_b64 = STANDARD.encode(&up.key_packet);
        let out = decrypt_attachment(&provider, &addr, &kp_b64, &up.data_packet).unwrap();
        assert_eq!(out, data);
    }

    #[test]
    fn transport_body_wraps_and_decrypts() {
        let provider = proton_crypto::new_pgp_provider();
        let (addr, _pub) = make_address(&provider, "me@example.com");
        let (mat, data_packet) = encrypt_for_transport(&provider, &addr, "transport body").unwrap();
        let key_packet = wrap_session_key_to_self(&provider, &addr, &mat).unwrap();
        // Reassemble as an attachment-style decrypt to prove the packets pair up.
        let kp_b64 = STANDARD.encode(&key_packet);
        let out = decrypt_attachment(&provider, &addr, &kp_b64, &data_packet).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "transport body");
    }
}
