//! The mailbox's address, the name of its Worker and bucket, and its password.

use hyperbox_core::contract::Error;
use hyperbox_providers::cloudflare::{DIGITS, NAME, is_label};
use sha2::{Digest, Sha256};

/// Characters of the password: 32 of 62 is about 190 bits. The Worker takes no less than 16.
const PASSWORD: usize = 32;
/// The longest address that a routing rule takes.
const LONGEST: usize = 90;
const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// An address that Email Routing, a Worker's tag and a mail header all take as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Address {
    /// In lower case, as Email Routing compares it.
    pub full: String,
    pub domain: String,
}

impl Address {
    /// `Invalid` for a name with other characters than letters, digits, `.`, `_` and `-`: `+`
    /// starts a subaddress in Email Routing, and a Worker's tag takes no `&` or `,`.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let bad = || {
            Error::Invalid(
                "Use letters, digits, dots, hyphens and underscores before the @ of the address."
                    .into(),
            )
        };
        let full = text.trim().to_ascii_lowercase();
        let (local, domain) = full.split_once('@').ok_or_else(bad)?;
        let local_ok = (1..=64).contains(&local.len())
            && local
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            && !local.starts_with('.')
            && !local.ends_with('.')
            && !local.contains("..");
        if !local_ok || !is_domain(domain) {
            return Err(bad());
        }
        if full.len() > LONGEST {
            return Err(Error::Invalid(format!(
                "Use a shorter address: Email Routing takes at most {LONGEST} characters."
            )));
        }
        Ok(Self {
            domain: domain.to_owned(),
            full,
        })
    }

    /// The name of the Worker and of the bucket. Names on `workers.dev` are public, so this one
    /// says nothing of the address, and it is the same on each computer.
    pub fn name(&self) -> String {
        format!("{NAME}{}", digest("mailbox", &self.full))
    }
}

/// The `workers.dev` name that Hyperbox makes for an account that has none. It is part of the
/// address of each Worker of the account.
pub(crate) fn workers_dev_name(account: &str) -> String {
    format!("hyperbox-{}", digest("workers.dev", account))
}

/// [`DIGITS`] hex digits: enough that two names of one account never meet.
fn digest(what: &str, text: &str) -> String {
    Sha256::digest(format!("hyperbox {what} {text}"))
        .iter()
        .take(DIGITS / 2)
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(crate) fn is_domain(text: &str) -> bool {
    text.len() <= 253 && text.contains('.') && text.split('.').all(is_label)
}

/// A new password from the system's random source.
pub(crate) fn new_password() -> Result<String, Error> {
    random(PASSWORD)
}

/// `length` letters and digits from the system's random source.
pub(crate) fn random(length: usize) -> Result<String, Error> {
    let mut text = String::with_capacity(length);
    while text.len() < length {
        let mut bytes = [0u8; 64];
        getrandom::fill(&mut bytes)
            .map_err(|_| Error::Storage("the system gave no random numbers".into()))?;
        // 248 is the largest multiple of 62 below 256: no character is more likely.
        text.extend(
            bytes
                .iter()
                .filter(|&&b| b < 248)
                .map(|&b| ALPHABET[usize::from(b % 62)] as char)
                .take(length - text.len()),
        );
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_lower_case_and_plain() {
        let address = Address::parse(" Lina.M-b_2@Example.com ").unwrap();
        assert_eq!(address.full, "lina.m-b_2@example.com");
        assert_eq!(address.domain, "example.com");
        for bad in [
            "",
            "lina",
            "@example.com",
            "lina@",
            "lina@com",
            "a+b@example.com",
            "a&b@example.com",
            "a,b@example.com",
            "a b@example.com",
            ".a@example.com",
            "a.@example.com",
            "a..b@example.com",
            "a@b@example.com",
            "l\u{ef}na@example.com",
            "lina@ex_ample.com",
            "lina@-a.com",
            "lina@a..com",
            "lina@example.com/x",
        ] {
            assert!(Address::parse(bad).is_err(), "{bad:?}");
        }
    }

    /// Else Cloudflare refuses the rule, which is the last change of a set-up.
    #[test]
    fn an_address_is_no_longer_than_a_routing_rule_takes() {
        let address = |length: usize| format!("{}@{}.com", "a".repeat(30), "b".repeat(length - 35));
        assert_eq!(address(90).len(), 90);
        assert!(Address::parse(&address(90)).is_ok());
        assert!(Address::parse(&address(91)).is_err());
    }

    #[test]
    fn a_name_is_the_same_each_time_and_does_not_show_the_address() {
        let name = |text: &str| Address::parse(text).unwrap().name();
        // Written out: another name would not find the mailboxes that exist.
        assert_eq!(name("lina@example.com"), "hyperbox-mail-b729c95a123c");
        assert_eq!(name("Lina@Example.com"), name("lina@example.com"));
        assert_ne!(name("lina@example.com"), name("lina@example.org"));
        assert!(is_label(&name("lina@example.com")));
        assert!(is_label(&workers_dev_name("0a1b")));
    }

    #[test]
    fn a_password_is_32_random_letters_and_digits() {
        let (a, b) = (new_password().unwrap(), new_password().unwrap());
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|b| b.is_ascii_alphanumeric()));
        assert_ne!(a, b);
    }
}
