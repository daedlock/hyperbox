//! The people the composer suggests for To, Cc and Bcc, and the search field's From and To.
//!
//! They come from the whole store (everyone the user wrote to, everyone who wrote personal
//! mail to the user) and from the desktop address book. The rank is frecency: each Message
//! weighs less as it ages (`Correspondent`), a sent Message weighs [`SENT_WEIGHT`] received
//! ones, and a person only in the address book ranks after everyone with mail. A typed text
//! matches without case and accents; a better match goes first, then the rank.

use std::collections::HashMap;

use hyperbox_avatars::BookAddress;
use hyperbox_store::Correspondent;
use icu_normalizer::DecomposingNormalizerBorrowed;
use serde::Serialize;

use super::valid_address;

/// How many received Messages one sent Message is worth: whom you write to matters most.
const SENT_WEIGHT: f64 = 4.0;

/// A person the To field suggests.
#[derive(Debug, Clone, Serialize)]
pub struct Person {
    /// The name, else the address.
    pub label: String,
    /// The address when `label` is a name; empty otherwise.
    pub hint: String,
    pub name: String,
    pub email: String,
    #[serde(skip)]
    rank: Rank,
    #[serde(skip)]
    keys: Keys,
}

/// What orders people before any text is typed.
#[derive(Debug, Clone, Default)]
struct Rank {
    /// Has mail with the user (not only an address book entry).
    mail: bool,
    score: f64,
    sent: u32,
    last_sent: i64,
    received: u32,
}

/// The folded (lower case, no accents) parts a typed word can match.
#[derive(Debug, Clone, Default)]
struct Keys {
    name: String,
    /// The words of the name.
    words: Vec<String>,
    email: String,
    /// The part before the `@`, and its pieces between `.`, `_`, `-` and `+`.
    local: Vec<String>,
    /// The domain, and each of its labels.
    domain: Vec<String>,
}

/// How well a typed text matches a person: better first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Match {
    /// A word is only inside the name or the address.
    Inside,
    /// A word starts the domain or one of its labels.
    Domain,
    /// Every word starts a word of the name, the address or its local part.
    Start,
}

/// The people in rank order.
#[derive(Debug, Default)]
pub struct Contacts {
    people: Vec<Person>,
    /// Person → the aliases they know the user by, the newest first; only people who know no
    /// other address of the user. All in lower case.
    aliases: HashMap<String, Vec<String>>,
}

impl Contacts {
    /// From the store's `mail` rows and the address `book`; the `own` addresses (the Accounts'
    /// addresses and identities) and invalid addresses are left out. An address gets the name
    /// its Messages carried most often, else the address book's.
    pub fn new(mail: &[Correspondent], book: &[BookAddress], own: &[String]) -> Self {
        struct Seen<'a> {
            email: &'a str,
            names: Vec<(&'a str, u32, i64)>,
            book_name: &'a str,
            rank: Rank,
            sent_weight: f64,
            received_weight: f64,
        }
        let usable = |email: &str| {
            !own.iter().any(|o| o.trim().eq_ignore_ascii_case(email)) && valid_address(email)
        };
        let mut found: HashMap<String, Seen> = HashMap::new();
        let key = |email: &str| email.trim().to_lowercase();
        for row in mail.iter().filter(|r| usable(r.email.trim())) {
            let p = found.entry(key(&row.email)).or_insert_with(|| Seen {
                email: row.email.trim(),
                names: Vec::new(),
                book_name: "",
                rank: Rank::default(),
                sent_weight: 0.0,
                received_weight: 0.0,
            });
            let name = row.name.trim();
            if !name.is_empty() && !name.eq_ignore_ascii_case(p.email) {
                p.names.push((
                    name,
                    row.sent + row.received,
                    row.last_sent.max(row.last_received),
                ));
            }
            p.rank.mail = true;
            p.rank.sent += row.sent;
            p.rank.last_sent = p.rank.last_sent.max(row.last_sent);
            p.rank.received += row.received;
            p.sent_weight += row.sent_weight;
            p.received_weight += row.received_weight;
        }
        for entry in book.iter().filter(|b| usable(b.email.trim())) {
            let p = found.entry(key(&entry.email)).or_insert_with(|| Seen {
                email: entry.email.trim(),
                names: Vec::new(),
                book_name: "",
                rank: Rank::default(),
                sent_weight: 0.0,
                received_weight: 0.0,
            });
            if p.book_name.is_empty() {
                p.book_name = entry.name.trim();
            }
        }
        let mut people: Vec<Person> = found
            .into_values()
            .map(|p| {
                // The name used most often, then the newest.
                let name = p
                    .names
                    .iter()
                    .fold(
                        HashMap::<&str, (u32, i64)>::new(),
                        |mut uses, &(n, count, last)| {
                            let u = uses.entry(n).or_default();
                            *u = (u.0 + count, u.1.max(last));
                            uses
                        },
                    )
                    .into_iter()
                    .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)))
                    .map_or(p.book_name, |(n, _)| n);
                let rank = Rank {
                    score: SENT_WEIGHT * p.sent_weight + p.received_weight,
                    ..p.rank
                };
                Person::new(name, p.email, rank)
            })
            .collect();
        people.sort_by(|a, b| {
            let (x, y) = (&a.rank, &b.rank);
            (y.mail, y.score, y.sent, y.last_sent, y.received)
                .partial_cmp(&(x.mail, x.score, x.sent, x.last_sent, x.received))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.label.cmp(&b.label))
                .then_with(|| a.email.cmp(&b.email))
        });
        Self {
            people,
            aliases: HashMap::new(),
        }
    }

    pub fn with_aliases(self, aliases: HashMap<String, Vec<String>>) -> Self {
        Self { aliases, ..self }
    }

    /// The aliases that the person at `email` knows the user by; empty when they know a real
    /// address, or nothing.
    pub fn aliases_of(&self, email: &str) -> &[String] {
        self.aliases
            .get(&email.trim().to_lowercase())
            .map_or(&[], Vec::as_slice)
    }

    /// The first `limit` people in rank order.
    pub fn top(&self, limit: usize) -> Vec<&Person> {
        self.people.iter().take(limit).collect()
    }

    /// At most `limit` people that `text` matches, without the addresses in `exclude` (the
    /// chips already there). Every word of `text` must match: the start of a word of the name,
    /// of the address or its local part, of the domain, or else anywhere inside the name or the
    /// address. People whose every word matches at a start go first, then the rank.
    pub fn suggest(&self, text: &str, exclude: &[String], limit: usize) -> Vec<&Person> {
        let words: Vec<String> = fold(text).split_whitespace().map(str::to_owned).collect();
        if words.is_empty() {
            return vec![];
        }
        let mut matches: Vec<(Match, &Person)> = self
            .people
            .iter()
            .filter(|p| {
                !exclude
                    .iter()
                    .any(|e| e.trim().eq_ignore_ascii_case(&p.email))
            })
            .filter_map(|p| p.matches(&words).map(|m| (m, p)))
            .collect();
        // Stable: people with the same match keep their rank order.
        matches.sort_by_key(|&(m, _)| std::cmp::Reverse(m));
        matches.into_iter().take(limit).map(|(_, p)| p).collect()
    }
}

impl Person {
    fn new(name: &str, email: &str, rank: Rank) -> Self {
        let folded = fold(email);
        let (local, domain) = folded.rsplit_once('@').unwrap_or((&folded, ""));
        let pieces = |whole: &str, separators: &[char]| -> Vec<String> {
            std::iter::once(whole)
                .chain(whole.split(separators).skip(1))
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let keys = Keys {
            name: fold(name),
            words: fold(name)
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .map(str::to_owned)
                .collect(),
            local: pieces(local, &['.', '_', '-', '+']),
            domain: pieces(domain, &['.']),
            email: folded.clone(),
        };
        let named = !name.is_empty();
        Self {
            label: if named { name } else { email }.to_string(),
            hint: if named { email } else { "" }.to_string(),
            name: name.to_string(),
            email: email.to_string(),
            rank,
            keys,
        }
    }

    /// How well the folded `words` match, or `None` when one does not match.
    fn matches(&self, words: &[String]) -> Option<Match> {
        let k = &self.keys;
        words
            .iter()
            .map(|w| {
                let w = w.as_str();
                if k.words.iter().any(|x| x.starts_with(w))
                    || k.name.starts_with(w)
                    || k.email.starts_with(w)
                    || k.local.iter().any(|x| x.starts_with(w))
                {
                    Some(Match::Start)
                } else if k.domain.iter().any(|x| x.starts_with(w)) {
                    Some(Match::Domain)
                } else if k.name.contains(w) || k.email.contains(w) {
                    Some(Match::Inside)
                } else {
                    None
                }
            })
            .min()
            .flatten()
    }
}

/// `text` in lower case without accents: "José Ørsted" is "jose orsted".
fn fold(text: &str) -> String {
    let lower = text.to_lowercase();
    let mut out = String::with_capacity(lower.len());
    for c in DecomposingNormalizerBorrowed::new_nfd()
        .normalize(&lower)
        .chars()
    {
        match c {
            // Combining marks: the accents that NFD splits off.
            '\u{0300}'..='\u{036f}'
            | '\u{1ab0}'..='\u{1aff}'
            | '\u{1dc0}'..='\u{1dff}'
            | '\u{20d0}'..='\u{20ff}'
            | '\u{fe20}'..='\u{fe2f}' => {}
            // Letters that NFD keeps whole.
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'þ' => out.push_str("th"),
            'ø' => out.push('o'),
            'ł' => out.push('l'),
            'đ' | 'ð' => out.push('d'),
            'ı' => out.push('i'),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;
    const NOW: i64 = 1_000 * DAY;
    const ME: &str = "me@example.com";

    /// A store row: `sent` Messages to the address, the last `sent_age` days ago, and
    /// `received` Messages from it, the last `received_age` days ago.
    fn row(name: &str, email: &str, sent: u32, sent_age: i64, received: u32) -> Correspondent {
        let weight = |n: u32, age: i64| n as f64 / (1.0 + age as f64 / 30.0);
        Correspondent {
            email: email.into(),
            name: name.into(),
            sent,
            last_sent: if sent > 0 { NOW - sent_age * DAY } else { 0 },
            sent_weight: weight(sent, sent_age),
            received,
            last_received: if received > 0 { NOW - DAY } else { 0 },
            received_weight: weight(received, 1),
        }
    }

    fn book(name: &str, email: &str) -> BookAddress {
        BookAddress {
            name: name.into(),
            email: email.into(),
        }
    }

    fn emails(people: Vec<&Person>) -> Vec<String> {
        people.into_iter().map(|p| p.email.clone()).collect()
    }

    fn contacts(mail: &[Correspondent], address_book: &[BookAddress]) -> Contacts {
        Contacts::new(mail, address_book, &[ME.into(), "Alias@Example.org".into()])
    }

    #[test]
    fn recent_sends_rank_first_then_counts_then_received() {
        let c = contacts(
            &[
                row("Old Friend", "old@example.com", 20, 900, 0),
                row("Recent", "recent@example.com", 2, 1, 0),
                row("Writer", "writer@example.com", 0, 0, 3),
                row("Once", "once@example.com", 1, 1, 0),
            ],
            &[],
        );
        assert_eq!(
            emails(c.top(10)),
            [
                "recent@example.com",
                "once@example.com",
                "writer@example.com",
                "old@example.com"
            ]
        );
    }

    #[test]
    fn the_name_used_most_often_wins_and_own_addresses_are_left_out() {
        let c = contacts(
            &[
                row("Lina", "lina@example.com", 1, 1, 0),
                row("Lina Haddad", "LINA@example.com", 3, 10, 0),
                row("", "lina@example.com", 0, 0, 2),
                row("lina@example.com", "lina@example.com", 9, 1, 0),
                row("Me", ME, 5, 1, 5),
                row("Me", "alias@example.org", 5, 1, 5),
                row("Bad", "not an address", 5, 1, 5),
            ],
            &[book("Me", "ME@example.com")],
        );
        let all = c.top(10);
        assert_eq!(all.len(), 1, "{all:#?}");
        assert_eq!(all[0].label, "Lina Haddad");
        assert_eq!(all[0].hint.to_lowercase(), "lina@example.com");
        assert_eq!(all[0].rank.sent, 13);
    }

    #[test]
    fn words_match_name_words_local_part_and_domain_without_case_or_accents() {
        let c = contacts(
            &[
                row("John Smith", "jsmith@acme.example", 1, 1, 0),
                row("José Ørsted", "jose.orsted@north.example", 1, 2, 0),
                row("Ann Lee", "ann@smithfield.example", 1, 3, 0),
                row("", "bob.jones@example.com", 1, 4, 0),
            ],
            &[],
        );
        let find = |text: &str| emails(c.suggest(text, &[], 10));
        assert_eq!(
            find("jo sm"),
            ["jsmith@acme.example"],
            "every word must match"
        );
        assert_eq!(find("SMITH jo"), ["jsmith@acme.example"]);
        assert_eq!(find("jose"), ["jose.orsted@north.example"]);
        assert_eq!(find("ørs"), ["jose.orsted@north.example"]);
        assert_eq!(find("ors"), ["jose.orsted@north.example"]);
        assert_eq!(
            find("jones"),
            ["bob.jones@example.com"],
            "a local part piece"
        );
        assert_eq!(find("north"), ["jose.orsted@north.example"], "the domain");
        assert_eq!(find("jsmith@a"), ["jsmith@acme.example"], "the address");
        assert!(find("zzz").is_empty());
        assert!(find("  ").is_empty());
        // A word start beats the domain, and the domain beats a word inside: Ann Lee ranks
        // first without text, but "smith" starts John's name and is only Ann's domain.
        assert_eq!(
            find("smith"),
            ["jsmith@acme.example", "ann@smithfield.example"]
        );
        assert_eq!(
            find("mith"),
            ["jsmith@acme.example", "ann@smithfield.example"],
            "inside matches keep the rank order"
        );
        assert_eq!(
            find("o"),
            [
                "jose.orsted@north.example",
                "jsmith@acme.example",
                "bob.jones@example.com",
            ],
            "a start first, then the inside matches in rank order"
        );
        // The chips already there are left out.
        assert_eq!(
            emails(c.suggest("j", &["JSMITH@acme.example".into()], 10)),
            ["jose.orsted@north.example", "bob.jones@example.com"]
        );
        assert_eq!(c.suggest("o", &[], 2).len(), 2, "at most `limit`");
    }

    #[test]
    fn address_book_people_follow_people_with_mail_unless_they_match_better() {
        let c = contacts(
            &[
                row("Sam Carter", "sam@example.com", 0, 0, 1),
                row("", "dana@example.com", 1, 1, 0),
                row("Oscar", "oscar@example.com", 0, 0, 1),
            ],
            &[
                book("Samira Book", "samira@example.net"),
                book("Dana Scully", "DANA@example.com"),
                book("Carla Sams", "carla@example.net"),
                book("Me", ME),
            ],
        );
        assert_eq!(
            emails(c.suggest("sam", &[], 10)),
            ["sam@example.com", "carla@example.net", "samira@example.net"]
        );
        // Mail wins over the book at the same match; a better match wins over mail: Carla
        // starts with "car", Oscar only has it inside.
        assert_eq!(
            emails(c.suggest("car", &[], 10)),
            ["sam@example.com", "carla@example.net", "oscar@example.com"]
        );
        // The book names a person whose mail has no name.
        let dana = &c.suggest("scully", &[], 1)[0];
        assert_eq!(
            (dana.label.as_str(), dana.hint.as_str()),
            ("Dana Scully", "dana@example.com")
        );
        assert!(
            c.suggest("me@", &[], 10).is_empty(),
            "own addresses from the book too"
        );
    }

    #[test]
    fn a_person_without_a_name_is_labelled_by_the_address() {
        let c = contacts(&[row("", "olga@example.net", 1, 1, 0)], &[]);
        let olga = &c.top(1)[0];
        assert_eq!(
            (olga.label.as_str(), olga.hint.as_str(), olga.name.as_str()),
            ("olga@example.net", "", "")
        );
        let json = serde_json::to_value(olga).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "label": "olga@example.net", "hint": "", "name": "", "email": "olga@example.net" })
        );
    }

    #[test]
    fn folding_drops_case_and_accents() {
        assert_eq!(fold("José ÅNGSTRÖM"), "jose angstrom");
        assert_eq!(fold("Straße Æsir Łódź Øre"), "strasse aesir lodz ore");
        assert_eq!(fold("李小龍"), "李小龍");
    }

    /// Untrusted text (typed, or names from mail headers) never panics.
    #[test]
    fn odd_text_never_panics() {
        let odd = [
            "\u{0301}",
            "@",
            "@@",
            "a@",
            "@b",
            "\u{0000}",
            "🙂 x",
            "İ",
            "ﬀ",
            "a\u{200d}b",
        ];
        let mail: Vec<Correspondent> = odd
            .iter()
            .map(|n| row(n, &format!("{}@x.example", n), 1, 1, 0))
            .collect();
        let c = contacts(&mail, &odd.iter().map(|n| book(n, n)).collect::<Vec<_>>());
        for text in odd {
            let _ = c.suggest(text, &[text.into()], 5);
        }
    }
}
