//! Agent keys: Hyperbox shows a key once, in the command it makes, and keeps only its SHA-256.
//! A key never goes to a log, a setting or an error text.

use sha2::{Digest, Sha256};

/// Every key starts with this, so a person can tell it from other secrets.
pub const PREFIX: &str = "hbk_";
/// Random characters after the prefix: 24 of 62 is about 143 bits.
const LENGTH: usize = 24;
const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// A new key from the system's random source.
pub fn new_key() -> std::io::Result<String> {
    let mut key = String::from(PREFIX);
    while key.len() < PREFIX.len() + LENGTH {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
        // 248 is the largest multiple of 62 below 256: no character is more likely.
        key.extend(
            bytes
                .iter()
                .filter(|&&b| b < 248)
                .map(|&b| ALPHABET[usize::from(b % 62)] as char)
                .take(PREFIX.len() + LENGTH - key.len()),
        );
    }
    Ok(key)
}

/// The stored form of a key.
pub fn hash(key: &str) -> String {
    Sha256::digest(key.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A key's shape: the prefix and the alphabet, at most 64 bytes. Anything else is never looked
/// up.
pub fn well_formed(key: &str) -> bool {
    key.len() <= 64
        && key
            .strip_prefix(PREFIX)
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| ALPHABET.contains(&b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_new_each_time_and_well_formed() {
        let (a, b) = (new_key().unwrap(), new_key().unwrap());
        assert_ne!(a, b);
        assert_eq!(a.len(), PREFIX.len() + LENGTH);
        assert!(well_formed(&a));
        assert_ne!(hash(&a), hash(&b));
        assert_eq!(hash(&a).len(), 64);
        assert!(!well_formed("hbk_"));
        assert!(!well_formed("hbk_abc def"));
        assert!(!well_formed("sk-abc"));
    }
}
