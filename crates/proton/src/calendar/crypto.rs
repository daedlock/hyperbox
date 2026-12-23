//! Proton Calendar cryptography: unlock a calendar's key with the account's address keys,
//! recover event session keys, and decrypt the signed and encrypted cards of an event.

use std::collections::HashMap;

use base64::{Engine, engine::general_purpose::STANDARD};
use hyperbox_core::contract::{Error, Result};
use proton_crypto::crypto::{
    DataEncoding, Decryptor, DecryptorSync, Encryptor, EncryptorSync, PGPProviderSync,
    SessionKeyAlgorithm, Signer, SignerSync, VerifiedData, Verifier, VerifierSync,
};
use secrecy::{ExposeSecret, SecretString};

use crate::calendar::api::{ApiEvent, Bootstrap, Card};
use crate::crypto::keys::{KeyStore, StoredKey};
use serde_json::{Value, json};

/// The active private keys of one Proton calendar. Each is stored as its armored key and the
/// passphrase that unlocks it, the same representation as the address keys.
#[derive(Clone)]
pub(crate) struct CalendarKeys {
    pub keys: Vec<StoredKey>,
    pub primary: StoredKey,
    /// The calendar member that opened the passphrase, and the address keys that sign events.
    pub member_id: String,
    pub address_keys: Vec<StoredKey>,
}

fn rejected() -> Error {
    Error::Rejected("Hyperbox could not decrypt Proton calendar data.".into())
}

fn import_privs<P: PGPProviderSync>(provider: &P, keys: &[StoredKey]) -> Vec<P::PrivateKey> {
    keys.iter()
        .filter_map(|k| {
            provider
                .private_key_import(
                    k.armored.as_bytes(),
                    k.passphrase.expose_secret().as_bytes(),
                    DataEncoding::Armor,
                )
                .ok()
        })
        .collect()
}

/// Decrypt the calendar passphrase with the account's address keys and unlock the calendar's
/// private keys. The passphrase belongs to the Member entry that names one of our addresses.
pub(crate) fn unlock_calendar_keys<P: PGPProviderSync>(
    provider: &P,
    key_store: &KeyStore,
    bootstrap: &Bootstrap,
) -> Result<CalendarKeys> {
    let members: HashMap<&str, &crate::calendar::api::ApiMember> = bootstrap
        .members
        .iter()
        .map(|m| (m.id.as_str(), m))
        .collect();
    let mut opened: Option<(String, String, Vec<StoredKey>)> = None;
    for mp in &bootstrap.passphrase.member_passphrases {
        if mp.passphrase.is_empty() {
            continue;
        }
        let (member_id, addresses): (String, Vec<_>) =
            if let Some(member) = members.get(mp.member_id.as_str()) {
                let addresses = if !member.address_id.is_empty() {
                    key_store.address(&member.address_id).into_iter().collect()
                } else {
                    key_store
                        .address_for_email(&member.email)
                        .into_iter()
                        .collect()
                };
                (member.id.clone(), addresses)
            } else {
                (mp.member_id.clone(), key_store.addresses.iter().collect())
            };
        if addresses.is_empty() {
            continue;
        }
        let stored: Vec<StoredKey> = addresses
            .iter()
            .flat_map(|a| a.keys.iter().cloned())
            .collect();
        let privs = import_privs(provider, &stored);
        if privs.is_empty() {
            continue;
        }
        if let Ok(verified) = provider
            .new_decryptor()
            .with_decryption_keys(privs.iter())
            .decrypt(mp.passphrase.as_bytes(), DataEncoding::Armor)
        {
            let text = String::from_utf8_lossy(verified.as_bytes()).into_owned();
            if !text.is_empty() {
                opened = Some((member_id, text, stored));
                break;
            }
        }
    }
    let (member_id, passphrase, address_keys) = opened.ok_or_else(|| {
        Error::Rejected("This Proton calendar's passphrase could not be unlocked.".into())
    })?;
    let mut keys = Vec::new();
    let mut primary_at = None;
    for key in &bootstrap.keys {
        if key.private_key.is_empty() || key.flags & 1 == 0 {
            continue;
        }
        let pass = SecretString::from(passphrase.clone());
        if provider
            .private_key_import(
                key.private_key.as_bytes(),
                pass.expose_secret().as_bytes(),
                DataEncoding::Armor,
            )
            .is_ok()
        {
            if key.flags & 2 != 0 {
                primary_at = Some(keys.len());
            }
            keys.push(StoredKey {
                armored: key.private_key.clone(),
                passphrase: pass,
            });
        }
    }
    let primary_at = primary_at.or_else(|| (!keys.is_empty()).then_some(0));
    let Some(primary_at) = primary_at else {
        return Err(Error::Rejected(
            "This Proton calendar's keys could not be unlocked.".into(),
        ));
    };
    let primary = keys[primary_at].clone();
    Ok(CalendarKeys {
        keys,
        primary,
        member_id,
        address_keys,
    })
}

fn packet_bytes(packet: &str) -> Result<Vec<u8>> {
    STANDARD.decode(packet).map_err(|_| rejected())
}

/// Decrypt a session-key packet with the first key set that opens it. `AddressKeyPacket` is
/// wrapped to the account's address key; `SharedKeyPacket` and `CalendarKeyPacket` are
/// wrapped to the calendar key. Trying both keeps shared and auto-added invitations readable.
fn session_key<P: PGPProviderSync>(
    provider: &P,
    packet: Option<&str>,
    key_sets: &[&[P::PrivateKey]],
) -> Option<P::SessionKey> {
    let packet = packet.filter(|p| !p.is_empty())?;
    let bytes = packet_bytes(packet).ok()?;
    for set in key_sets {
        if set.is_empty() {
            continue;
        }
        if let Ok(sk) = provider
            .new_decryptor()
            .with_decryption_keys(set.iter())
            .decrypt_session_key(&bytes)
        {
            return Some(sk);
        }
    }
    None
}

/// Decrypt one encrypted card with an already recovered session key.
fn decrypt_with_key<P: PGPProviderSync>(
    provider: &P,
    sk: &P::SessionKey,
    data: &str,
) -> Result<String> {
    let bytes = STANDARD.decode(data.trim()).map_err(|_| rejected())?;
    let verified = provider
        .new_decryptor()
        .with_session_key_ref(sk)
        .decrypt(&bytes, DataEncoding::Bytes)
        .map_err(|_| rejected())?;
    Ok(String::from_utf8_lossy(verified.as_bytes()).into_owned())
}

fn verify_card<P: PGPProviderSync>(
    provider: &P,
    keys: &[P::PublicKey],
    data: &str,
    signature: Option<&str>,
) -> Result<()> {
    let signature = signature
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(rejected)?;
    if keys.is_empty() {
        // Like the web client, an event from an author whose keys we do not have is usable
        // but unverified. Keys of the account's own addresses are always available here.
        return Ok(());
    }
    provider
        .new_verifier()
        .with_verification_keys(keys.iter())
        .verify_detached(data.as_bytes(), signature.as_bytes(), DataEncoding::Armor)
        .map(|_| ())
        .map_err(|_| rejected())
}

fn card_text<P: PGPProviderSync>(
    provider: &P,
    card: &Card,
    sk: Option<&P::SessionKey>,
    keys: &[P::PublicKey],
) -> Result<Option<String>> {
    match card.kind {
        0 => Ok(card.data.clone().filter(|d| !d.is_empty())),
        2 => {
            let Some(text) = card.data.clone().filter(|d| !d.trim().is_empty()) else {
                return Ok(None);
            };
            verify_card(provider, keys, &text, card.signature.as_deref())?;
            Ok(Some(text))
        }
        1 => {
            let data = card.data.as_deref().unwrap_or("");
            if data.is_empty() {
                return Ok(None);
            }
            let sk = sk.ok_or_else(rejected)?;
            decrypt_with_key(provider, sk, data).map(Some)
        }
        3 => {
            let data = card.data.as_deref().unwrap_or("");
            if data.is_empty() {
                return Ok(None);
            }
            let sk = sk.ok_or_else(rejected)?;
            let text = decrypt_with_key(provider, sk, data)?;
            verify_card(provider, keys, &text, card.signature.as_deref())?;
            Ok(Some(text))
        }
        _ => Ok(None),
    }
}

/// The author public keys this account can verify event cards with: the account's own address
/// keys. External authors stay readable without verification, as in the web client.
fn author_public_keys<P: PGPProviderSync>(
    provider: &P,
    key_store: &KeyStore,
) -> HashMap<String, Vec<P::PublicKey>> {
    let mut out: HashMap<String, Vec<P::PublicKey>> = HashMap::new();
    for address in &key_store.addresses {
        let mut pubs = Vec::new();
        for key in &address.keys {
            let Ok(private) = provider.private_key_import(
                key.armored.as_bytes(),
                key.passphrase.expose_secret().as_bytes(),
                DataEncoding::Armor,
            ) else {
                continue;
            };
            if let Ok(public) = provider.private_key_to_public_key(&private) {
                pubs.push(public);
            }
        }
        if !pubs.is_empty() {
            out.insert(address.email.to_ascii_lowercase(), pubs);
        }
    }
    out
}

/// Decrypt an event's cards and merge their VEVENT properties into one VCALENDAR document.
/// The order matches the web client: shared cards, then calendar cards, then attendee cards.
pub(crate) fn decrypt_event<P: PGPProviderSync>(
    provider: &P,
    calendar_keys: &CalendarKeys,
    key_store: &KeyStore,
    event: &ApiEvent,
) -> Result<String> {
    let cal_privs = import_privs(provider, &calendar_keys.keys);
    let address_keys: Vec<StoredKey> = key_store
        .addresses
        .iter()
        .flat_map(|a| a.keys.iter().cloned())
        .collect();
    let addr_privs = import_privs(provider, &address_keys);

    let shared_key_sets: Vec<&[P::PrivateKey]> = if event
        .address_key_packet
        .as_deref()
        .is_some_and(|p| !p.is_empty())
    {
        vec![&addr_privs[..], &cal_privs[..]]
    } else {
        vec![&cal_privs[..], &addr_privs[..]]
    };
    let shared_packet = event
        .address_key_packet
        .as_deref()
        .filter(|p| !p.is_empty())
        .or(event.shared_key_packet.as_deref());
    let shared_sk = session_key(provider, shared_packet, &shared_key_sets);
    let calendar_sk = session_key(
        provider,
        event.calendar_key_packet.as_deref(),
        &[&cal_privs[..], &addr_privs[..]],
    );

    let known_keys = author_public_keys(provider, key_store);
    let keys_for = |card: &Card| {
        let author = if card.author.trim().is_empty() {
            event.author.trim()
        } else {
            card.author.trim()
        };
        known_keys
            .get(&author.to_ascii_lowercase())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    };

    let mut cards_text = Vec::new();
    for card in &event.shared_events {
        if let Some(text) = card_text(provider, card, shared_sk.as_ref(), keys_for(card))? {
            cards_text.push(text);
        }
    }
    for card in &event.calendar_events {
        let sk = calendar_sk.as_ref().or(shared_sk.as_ref());
        if let Some(text) = card_text(provider, card, sk, keys_for(card))? {
            cards_text.push(text);
        }
    }
    for card in &event.attendees_events {
        if let Some(text) = card_text(provider, card, shared_sk.as_ref(), keys_for(card))? {
            cards_text.push(text);
        }
    }
    if cards_text.is_empty() {
        return Err(rejected());
    }
    merge_cards(&cards_text, &event.uid).ok_or_else(rejected)
}

/// Merge cards of partial VEVENTs: a later card replaces each property it names, exactly as
/// the web client's object spread does, and adds properties the earlier cards did not have.
fn merge_cards(cards: &[String], fallback_uid: &str) -> Option<String> {
    let mut properties: Vec<(String, Vec<String>)> = Vec::new();
    let mut saw_any = false;
    for card in cards {
        let groups = vevent_property_groups(card);
        if groups.is_empty() {
            continue;
        }
        saw_any = true;
        for (name, lines) in groups {
            if let Some(slot) = properties.iter_mut().find(|(n, _)| *n == name) {
                slot.1 = lines;
            } else {
                properties.push((name, lines));
            }
        }
    }
    if !saw_any {
        return None;
    }
    if !properties.iter().any(|(n, _)| n == "UID") && !fallback_uid.is_empty() {
        properties.push(("UID".into(), vec![format!("UID:{fallback_uid}")]));
    }
    let mut out = String::from(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Hyperbox//Proton Calendar//EN\r\nBEGIN:VEVENT\r\n",
    );
    for (_, lines) in properties {
        for line in lines {
            out.push_str(&line);
            out.push_str("\r\n");
        }
    }
    out.push_str("END:VEVENT\r\nEND:VCALENDAR\r\n");
    Some(out)
}

/// The VEVENT properties of one card, grouped by name. Continuation lines are joined to their
/// property line; component wrappers (VCALENDAR, VEVENT) are dropped.
fn vevent_property_groups(card: &str) -> Vec<(String, Vec<String>)> {
    let mut logical: Vec<String> = Vec::new();
    for raw in card.lines() {
        let line = raw.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(last) = logical.last_mut() {
                last.push_str(&line[1..]);
            }
            continue;
        }
        logical.push(line.to_owned());
    }
    let mut in_vevent = false;
    let mut saw_vevent = false;
    let mut props: Vec<String> = Vec::new();
    for line in logical {
        let upper = line.to_ascii_uppercase();
        if upper.starts_with("BEGIN:VEVENT") {
            in_vevent = true;
            saw_vevent = true;
            continue;
        }
        if upper.starts_with("END:VEVENT") {
            in_vevent = false;
            continue;
        }
        if saw_vevent {
            if in_vevent {
                props.push(line);
            }
        } else if !upper.starts_with("BEGIN:VCALENDAR")
            && !upper.starts_with("END:VCALENDAR")
            && !upper.starts_with("BEGIN:")
            && !upper.starts_with("END:")
        {
            // Some cards are bare property lists; keep them.
            props.push(line);
        }
    }
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for line in props {
        let name = line
            .split([':', ';'])
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        if name.is_empty() {
            continue;
        }
        if let Some(slot) = groups.iter_mut().find(|(n, _)| *n == name) {
            slot.1.push(line);
        } else {
            groups.push((name, vec![line]));
        }
    }
    groups
}

/// One received event record after encryption, in the API's card representation.
pub(crate) struct EncryptedEvent {
    /// Present for a create: the shared session key wrapped to the calendar's primary key.
    pub shared_key_packet: Option<String>,
    pub shared_events: Vec<Value>,
    pub calendar_events: Vec<Value>,
    pub attendees_events: Vec<Value>,
}

/// The plaintext VEVENT parts of one Proton event record, each in a VCALENDAR wrapper.
#[derive(Clone, Debug)]
pub(crate) struct CardSet {
    pub recurrence_id: Option<String>,
    pub shared_signed: String,
    pub shared_encrypted: String,
    pub calendar_signed: Option<String>,
    pub attendees: Option<String>,
}

/// Split an iCalendar object's VEVENTs into the property groups Proton stores as cards.
pub(crate) fn split_event_cards(ics: &str, fallback_uid: &str) -> Vec<CardSet> {
    let blocks = vevent_blocks(ics);
    blocks
        .into_iter()
        .filter_map(|lines| card_set(&lines, fallback_uid))
        .collect()
}

fn card_set(block: &[String], fallback_uid: &str) -> Option<CardSet> {
    const SHARED_SIGNED: &[&str] = &[
        "UID",
        "DTSTAMP",
        "DTSTART",
        "DTEND",
        "DURATION",
        "RECURRENCE-ID",
        "RRULE",
        "ORGANIZER",
        "SEQUENCE",
        "X-PM-CONFERENCE-ID",
        "X-PM-CONFERENCE-PASSWORD",
    ];
    const CAL_SIGNED: &[&str] = &["EXDATE", "STATUS", "TRANSP"];
    let name_of = |line: &String| {
        line.split([':', ';'])
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase()
    };
    let mut shared_signed = Vec::new();
    let mut shared_encrypted = Vec::new();
    let mut cal_signed = Vec::new();
    let mut attendees = Vec::new();
    let mut uid = None;
    let mut dtstamp = None;
    let mut recurrence_id = None;
    for line in block {
        let name = name_of(line);
        if name == "UID" {
            uid = Some(line.clone());
        }
        if name == "DTSTAMP" {
            dtstamp = Some(line.clone());
        }
        if name == "RECURRENCE-ID" {
            recurrence_id = line
                .split_once(':')
                .map(|(_, v)| v.trim().to_owned())
                .filter(|v| !v.is_empty());
        }
        if name == "ATTENDEE" {
            attendees.push(line.clone());
        } else if SHARED_SIGNED.contains(&name.as_str()) {
            shared_signed.push(line.clone());
            if name == "EXDATE" {
                cal_signed.push(line.clone());
            }
        } else if CAL_SIGNED.contains(&name.as_str()) {
            cal_signed.push(line.clone());
        } else if name == "COMMENT" {
            // Proton's encrypted calendar card; Hyperbox does not edit comments.
        } else {
            shared_encrypted.push(line.clone());
        }
    }
    let uid = uid.unwrap_or_else(|| format!("UID:{fallback_uid}"));
    let dtstamp = dtstamp
        .unwrap_or_else(|| format!("DTSTAMP:{}", chrono::Utc::now().format("%Y%m%dT%H%M%SZ")));
    let with_required = |mut lines: Vec<String>| {
        if !lines.iter().any(|l| name_of(l) == "UID") {
            lines.insert(0, uid.clone());
        }
        if !lines.iter().any(|l| name_of(l) == "DTSTAMP") {
            lines.push(dtstamp.clone());
        }
        lines
    };
    shared_signed = with_required(shared_signed);
    shared_encrypted = with_required(shared_encrypted);
    let calendar_signed = if cal_signed.is_empty() {
        None
    } else {
        Some(wrap_card(&with_required(cal_signed)))
    };
    let attendees = if attendees.is_empty() {
        None
    } else {
        Some(wrap_card(&with_required(attendees)))
    };
    Some(CardSet {
        recurrence_id,
        shared_signed: wrap_card(&shared_signed),
        shared_encrypted: wrap_card(&shared_encrypted),
        calendar_signed,
        attendees,
    })
}

fn wrap_card(lines: &[String]) -> String {
    let mut out = String::from(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Hyperbox//Proton Calendar//EN\r\nBEGIN:VEVENT\r\n",
    );
    for line in lines {
        out.push_str(line);
        out.push_str("\r\n");
    }
    out.push_str("END:VEVENT\r\nEND:VCALENDAR\r\n");
    out
}

/// The VEVENT property lines of an iCalendar text, one block per VEVENT, unfolded.
fn vevent_blocks(ics: &str) -> Vec<Vec<String>> {
    let mut logical: Vec<String> = Vec::new();
    for raw in ics.lines() {
        let line = raw.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(last) = logical.last_mut() {
                last.push_str(&line[1..]);
            }
            continue;
        }
        logical.push(line.to_owned());
    }
    let mut blocks = Vec::new();
    let mut current: Option<Vec<String>> = None;
    for line in logical {
        let upper = line.to_ascii_uppercase();
        if upper.starts_with("BEGIN:VEVENT") {
            current = Some(Vec::new());
            continue;
        }
        if upper.starts_with("END:VEVENT") {
            if let Some(block) = current.take() {
                blocks.push(block);
            }
            continue;
        }
        if let Some(block) = current.as_mut() {
            if upper.starts_with("BEGIN:") || upper.starts_with("END:") {
                continue;
            }
            block.push(line);
        }
    }
    blocks
}

/// Encrypt one event record into Proton's signed/encrypted cards. With `existing`, the
/// update keeps that record's shared session key, as the web client does.
pub(crate) fn encrypt_event<P: PGPProviderSync>(
    provider: &P,
    calendar_keys: &CalendarKeys,
    key_store: &KeyStore,
    cards: &CardSet,
    existing: Option<&ApiEvent>,
) -> Result<EncryptedEvent> {
    if cards.shared_signed.is_empty() || cards.shared_encrypted.is_empty() {
        return Err(rejected());
    }
    let signing_keys = import_privs(provider, &calendar_keys.address_keys);
    let signing = signing_keys.first().ok_or_else(rejected)?;
    let (session, new_key) = match existing {
        Some(event) => {
            let key = shared_session_key(provider, calendar_keys, key_store, event)
                .ok_or_else(rejected)?;
            (key, false)
        }
        None => {
            let key = provider
                .session_key_generate(SessionKeyAlgorithm::Aes256)
                .map_err(|_| rejected())?;
            (key, true)
        }
    };
    let signed_card = |provider: &P, plaintext: &str| -> Result<Value> {
        let signature = provider
            .new_signer()
            .with_signing_key(signing)
            .sign_detached(plaintext.as_bytes(), DataEncoding::Armor)
            .map_err(|_| rejected())?;
        let signature = String::from_utf8(signature).map_err(|_| rejected())?;
        Ok(json!({
            "Type": 2u8,
            "Data": plaintext,
            "Signature": signature,
        }))
    };
    let encrypted_card = |provider: &P, plaintext: &str| -> Result<Value> {
        let data = provider
            .new_encryptor()
            .with_session_key_ref(&session)
            .encrypt_raw(plaintext.as_bytes(), DataEncoding::Bytes)
            .map_err(|_| rejected())?;
        let signature = provider
            .new_signer()
            .with_signing_key(signing)
            .sign_detached(plaintext.as_bytes(), DataEncoding::Armor)
            .map_err(|_| rejected())?;
        let signature = String::from_utf8(signature).map_err(|_| rejected())?;
        Ok(json!({
            "Type": 3u8,
            "Data": STANDARD.encode(data),
            "Signature": signature,
        }))
    };
    let shared_events = vec![
        signed_card(provider, &cards.shared_signed)?,
        encrypted_card(provider, &cards.shared_encrypted)?,
    ];
    let calendar_events = match &cards.calendar_signed {
        Some(text) => vec![signed_card(provider, text)?],
        None => Vec::new(),
    };
    let attendees_events = match &cards.attendees {
        Some(text) => vec![encrypted_card(provider, text)?],
        None => Vec::new(),
    };
    let shared_key_packet = if new_key {
        let key = provider
            .private_key_import(
                calendar_keys.primary.armored.as_bytes(),
                calendar_keys.primary.passphrase.expose_secret().as_bytes(),
                DataEncoding::Armor,
            )
            .map_err(|_| rejected())?;
        let public = provider
            .private_key_to_public_key(&key)
            .map_err(|_| rejected())?;
        let packet = provider
            .new_encryptor()
            .with_encryption_key(&public)
            .encrypt_session_key(&session)
            .map_err(|_| rejected())?;
        Some(STANDARD.encode(packet))
    } else {
        None
    };
    Ok(EncryptedEvent {
        shared_key_packet,
        shared_events,
        calendar_events,
        attendees_events,
    })
}

/// Recover the shared session key of an existing event record.
fn shared_session_key<P: PGPProviderSync>(
    provider: &P,
    calendar_keys: &CalendarKeys,
    key_store: &KeyStore,
    event: &ApiEvent,
) -> Option<P::SessionKey> {
    let cal_privs = import_privs(provider, &calendar_keys.keys);
    let address_keys: Vec<StoredKey> = key_store
        .addresses
        .iter()
        .flat_map(|a| a.keys.iter().cloned())
        .collect();
    let addr_privs = import_privs(provider, &address_keys);
    let sets: Vec<&[P::PrivateKey]> = if event
        .address_key_packet
        .as_deref()
        .is_some_and(|p| !p.is_empty())
    {
        vec![&addr_privs[..], &cal_privs[..]]
    } else {
        vec![&cal_privs[..], &addr_privs[..]]
    };
    let packet = event
        .address_key_packet
        .as_deref()
        .filter(|p| !p.is_empty())
        .or(event.shared_key_packet.as_deref())?;
    session_key(provider, Some(packet), &sets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::api::{ApiEvent, ApiMember, CalendarKey, CalendarPassphrase, Card};
    use crate::calendar::convert;
    use crate::crypto::keys::{AddressKeys, KeyStore};
    use proton_crypto::crypto::{
        Encryptor, EncryptorSync, KeyGenerator, KeyGeneratorAlgorithm, KeyGeneratorSync,
        PGPMessage, SessionKeyAlgorithm,
    };
    use secrecy::SecretString;

    fn make_address<P: PGPProviderSync>(provider: &P, email: &str) -> (KeyStore, P::PublicKey) {
        let pass = "addr-pass";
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
        let store = KeyStore {
            addresses: vec![AddressKeys {
                address_id: "addr1".into(),
                email: email.into(),
                keys: vec![StoredKey {
                    armored,
                    passphrase: SecretString::from(pass.to_string()),
                }],
            }],
        };
        (store, pubk)
    }

    fn make_calendar_key<P: PGPProviderSync>(provider: &P, pass: &str) -> (String, P::PublicKey) {
        let key = provider
            .new_key_generator()
            .with_user_id("Calendar key", "")
            .with_algorithm(KeyGeneratorAlgorithm::ECC)
            .generate()
            .unwrap();
        let locked = provider
            .private_key_export(&key, pass, DataEncoding::Armor)
            .unwrap()
            .as_ref()
            .to_vec();
        let pubk = provider.private_key_to_public_key(&key).unwrap();
        (String::from_utf8(locked).unwrap(), pubk)
    }

    fn sign<P: PGPProviderSync>(provider: &P, store: &KeyStore, text: &str) -> String {
        let key = &store.addresses[0].keys[0];
        let private = provider
            .private_key_import(
                key.armored.as_bytes(),
                key.passphrase.expose_secret().as_bytes(),
                DataEncoding::Armor,
            )
            .unwrap();
        let signature = provider
            .new_signer()
            .with_signing_key(&private)
            .sign_detached(text.as_bytes(), DataEncoding::Armor)
            .unwrap();
        String::from_utf8(signature).unwrap()
    }

    fn encrypted_card<P: PGPProviderSync>(
        provider: &P,
        session: &P::SessionKey,
        plaintext: &str,
        signature_over: &str,
        author: &str,
        store: &KeyStore,
    ) -> Card {
        let data = provider
            .new_encryptor()
            .with_session_key_ref(session)
            .encrypt_raw(plaintext.as_bytes(), DataEncoding::Bytes)
            .unwrap();
        Card {
            kind: 3,
            data: Some(STANDARD.encode(data)),
            signature: Some(sign(provider, store, signature_over)),
            author: author.into(),
        }
    }

    fn signed_card<P: PGPProviderSync>(
        provider: &P,
        plaintext: &str,
        author: &str,
        store: &KeyStore,
    ) -> Card {
        Card {
            kind: 2,
            data: Some(plaintext.into()),
            signature: Some(sign(provider, store, plaintext)),
            author: author.into(),
        }
    }

    fn event_with(shared_events: Vec<Card>, packet: String) -> ApiEvent {
        ApiEvent {
            id: "eid1".into(),
            uid: "ev1".into(),
            shared_key_packet: Some(packet),
            shared_events,
            is_organizer: Some(1),
            ..Default::default()
        }
    }

    #[test]
    fn unlocks_calendar_keys_and_verifies_signed_and_encrypted_cards() {
        let provider = crate::crypto::provider();
        let (store, addr_pub) = make_address(&provider, "me@example.com");
        let cal_pass = "calendar-passphrase";
        let (cal_priv, cal_pub) = make_calendar_key(&provider, cal_pass);

        let encrypted_pass = provider
            .new_encryptor()
            .with_encryption_key(&addr_pub)
            .with_utf8()
            .encrypt(cal_pass.as_bytes())
            .unwrap()
            .armor()
            .unwrap();
        let encrypted_pass = String::from_utf8(encrypted_pass).unwrap();
        let bootstrap = Bootstrap {
            keys: vec![CalendarKey {
                private_key: cal_priv,
                flags: 3,
            }],
            passphrase: CalendarPassphrase {
                member_passphrases: vec![crate::calendar::api::MemberPassphrase {
                    member_id: "m1".into(),
                    passphrase: encrypted_pass,
                }],
            },
            members: vec![ApiMember {
                id: "m1".into(),
                address_id: "addr1".into(),
                email: "me@example.com".into(),
                ..Default::default()
            }],
        };
        let keys = unlock_calendar_keys(&provider, &store, &bootstrap).unwrap();

        let session = provider
            .session_key_generate(SessionKeyAlgorithm::Aes256)
            .unwrap();
        let secret_card = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:ev1\r\n\
DTSTAMP:20260101T000000Z\r\nSUMMARY:Secret Standup\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let packet = provider
            .new_encryptor()
            .with_encryption_key(&cal_pub)
            .encrypt_session_key(&session)
            .unwrap();
        let signed_card_text = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:ev1\r\n\
DTSTAMP:20260101T000000Z\r\nDTSTART:20260101T100000Z\r\nDTEND:20260101T110000Z\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";
        let event = event_with(
            vec![
                signed_card(&provider, signed_card_text, "me@example.com", &store),
                encrypted_card(
                    &provider,
                    &session,
                    secret_card,
                    secret_card,
                    "me@example.com",
                    &store,
                ),
            ],
            STANDARD.encode(packet.clone()),
        );
        let ics = decrypt_event(&provider, &keys, &store, &event).unwrap();
        assert!(ics.contains("SUMMARY:Secret Standup"));
        let objects =
            convert::convert_event(&ics, "UTC", "eid1", "42", &["me@example.com"], Some(1));
        assert_eq!(objects.len(), 1);
        let items = &objects[0].1;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].event.title, "Secret Standup");
        assert_eq!(items[0].instance.as_deref(), Some("eid1"));
        assert_eq!(items[0].event.details.etag, "42");

        // A tampered signed card from a known author is refused.
        let mut tampered_text = signed_card_text.replace("20260101T100000Z", "20260101T120000Z");
        tampered_text.push(' ');
        let tampered = event_with(
            vec![Card {
                data: Some(tampered_text),
                ..event.shared_events[0].clone()
            }],
            STANDARD.encode(packet.clone()),
        );
        assert!(decrypt_event(&provider, &keys, &store, &tampered).is_err());

        // A tampered encrypted-and-signed card is refused too.
        let tampered_secret = secret_card.replace("Secret Standup", "Tampered");
        let tampered_encrypted = event_with(
            vec![encrypted_card(
                &provider,
                &session,
                &tampered_secret,
                secret_card,
                "me@example.com",
                &store,
            )],
            STANDARD.encode(packet.clone()),
        );
        assert!(decrypt_event(&provider, &keys, &store, &tampered_encrypted).is_err());

        // A signed card without a signature is refused.
        let unsigned = event_with(
            vec![Card {
                signature: None,
                ..event.shared_events[0].clone()
            }],
            STANDARD.encode(packet.clone()),
        );
        assert!(decrypt_event(&provider, &keys, &store, &unsigned).is_err());

        // An author whose keys we do not have stays usable, as in the web client.
        let external = event_with(
            vec![encrypted_card(
                &provider,
                &session,
                &tampered_secret,
                secret_card,
                "stranger@example.com",
                &store,
            )],
            STANDARD.encode(packet),
        );
        let ics = decrypt_event(&provider, &keys, &store, &external).unwrap();
        assert!(ics.contains("SUMMARY:Tampered"));
    }

    #[test]
    fn encrypts_cards_and_keeps_the_session_key_on_update() {
        let provider = crate::crypto::provider();
        let (store, addr_pub) = make_address(&provider, "me@example.com");
        let cal_pass = "calendar-passphrase";
        let (cal_priv, _cal_pub) = make_calendar_key(&provider, cal_pass);
        let encrypted_pass = provider
            .new_encryptor()
            .with_encryption_key(&addr_pub)
            .with_utf8()
            .encrypt(cal_pass.as_bytes())
            .unwrap()
            .armor()
            .unwrap();
        let bootstrap = Bootstrap {
            keys: vec![CalendarKey {
                private_key: cal_priv,
                flags: 3,
            }],
            passphrase: CalendarPassphrase {
                member_passphrases: vec![crate::calendar::api::MemberPassphrase {
                    member_id: "m1".into(),
                    passphrase: String::from_utf8(encrypted_pass).unwrap(),
                }],
            },
            members: vec![ApiMember {
                id: "m1".into(),
                address_id: "addr1".into(),
                email: "me@example.com".into(),
                ..Default::default()
            }],
        };
        let keys = unlock_calendar_keys(&provider, &store, &bootstrap).unwrap();
        let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:ev1\r\n\
DTSTAMP:20260101T000000Z\r\nDTSTART:20260101T100000Z\r\nDTEND:20260101T110000Z\r\n\
SUMMARY:Made here\r\nDESCRIPTION:Notes\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let cards = split_event_cards(ics, "ev1");
        assert_eq!(cards.len(), 1);
        let enc = encrypt_event(&provider, &keys, &store, &cards[0], None).unwrap();
        assert!(enc.shared_key_packet.is_some());
        {
            let card = &enc.shared_events[0];
            let data = card.get("Data").unwrap().as_str().unwrap();
            let sig = card.get("Signature").unwrap().as_str().unwrap();
            let res = provider
                .new_verifier()
                .with_verification_keys(std::iter::once(&addr_pub))
                .verify_detached(data.as_bytes(), sig.as_bytes(), DataEncoding::Armor);
            assert!(res.is_ok(), "signature verifies: {:?}", res.err());
        }
        let as_cards = |values: &[Value]| -> Vec<Card> {
            values
                .iter()
                .clone()
                .map(|value| {
                    let mut card: Card = serde_json::from_value(value.clone()).unwrap();
                    card.author = "me@example.com".into();
                    card
                })
                .collect()
        };
        let packet = enc.shared_key_packet.clone();
        let event = ApiEvent {
            id: "eid1".into(),
            uid: "ev1".into(),
            shared_key_packet: packet.clone(),
            shared_events: as_cards(&enc.shared_events),
            is_organizer: Some(1),
            ..Default::default()
        };
        let text = decrypt_event(&provider, &keys, &store, &event).unwrap();
        assert!(text.contains("SUMMARY:Made here"));
        assert!(text.contains("DESCRIPTION:Notes"));

        let updated_ics = ics.replace("Made here", "Renamed");
        let updated_cards = split_event_cards(&updated_ics, "ev1");
        let updated =
            encrypt_event(&provider, &keys, &store, &updated_cards[0], Some(&event)).unwrap();
        assert!(updated.shared_key_packet.is_none());
        let updated_event = ApiEvent {
            id: "eid1".into(),
            uid: "ev1".into(),
            shared_key_packet: packet,
            shared_events: as_cards(&updated.shared_events),
            is_organizer: Some(1),
            ..Default::default()
        };
        let renamed = decrypt_event(&provider, &keys, &store, &updated_event).unwrap();
        assert!(renamed.contains("SUMMARY:Renamed"));
    }
}
