//! The parts of a mail address that setup reads. The domain goes into URLs and DNS queries, so
//! it is checked here, once.

/// The text looks like a mail address: a name part, one `@`, and a domain with a dot.
pub fn is_address(text: &str) -> bool {
    domain_of(text).is_some() && local_part(text).is_some()
}

/// The name part of an address, when it is plausible.
pub fn local_part(address: &str) -> Option<&str> {
    let (local, _) = address.trim().rsplit_once('@')?;
    let ok = !local.is_empty()
        && local.len() <= 64
        && !local
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '@');
    ok.then_some(local)
}

/// The domain of an address, lowercase, only when it is a valid host name: it goes into URLs
/// and DNS queries.
pub fn domain_of(address: &str) -> Option<String> {
    let (_, domain) = address.trim().rsplit_once('@')?;
    let domain = domain.to_ascii_lowercase();
    is_host(&domain).then_some(domain)
}

/// A DNS host name with at least two labels (ASCII; no IP literals).
pub fn is_host(name: &str) -> bool {
    let label_ok = |l: &str| {
        (1..=63).contains(&l.len())
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !l.starts_with('-')
            && !l.ends_with('-')
    };
    // Numeric final labels are interpreted as IPv4 by URL parsers (including short forms).
    name.len() <= 253
        && name.contains('.')
        && name.split('.').all(label_ok)
        && name
            .rsplit('.')
            .next()
            .is_some_and(|label| !label.bytes().all(|b| b.is_ascii_digit()))
}

/// Random inputs for fuzz-style tests: bytes from an alphabet of syntax characters, so the
/// parsers see many near-valid shapes. Seeded, so a failure repeats.
#[cfg(test)]
pub(crate) fn fuzz_inputs(alphabet: &[u8], count: usize) -> Vec<Vec<u8>> {
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    (0..count)
        .map(|_| {
            let len = (next() % 200) as usize;
            (0..len)
                .map(|_| alphabet[(next() % alphabet.len() as u64) as usize])
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        for good in ["lina@example.com", " lina.b+tag@mail.example.co.uk "] {
            assert!(is_address(good), "{good}");
        }
        for bad in [
            "",
            "lina",
            "lina@",
            "@example.com",
            "lina@example",
            "li na@example.com",
            "lina@exa mple.com",
            "lina@example.com/path",
            "lina@example.com?x=1",
            "lina@-example.com",
            "lina@example..com",
            "lina@127.0.0.1",
            "lina@127.1",
            "lina@bücher.example",
        ] {
            assert!(!is_address(bad), "{bad}");
        }
        assert_eq!(
            domain_of("Lina@Example.COM").as_deref(),
            Some("example.com")
        );
    }

    #[test]
    fn survives_garbage_addresses() {
        for input in fuzz_inputs(b"@.-a1 \t/?#%\xc3\xa9", 5000) {
            let text = String::from_utf8_lossy(&input);
            if let Some(domain) = domain_of(&text) {
                assert!(
                    domain
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
                );
            }
            let _ = is_address(&text);
            let _ = crate::by_address(&text);
        }
    }
}
