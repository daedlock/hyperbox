//! What the DNS records of a domain say about its mail.

use serde::{Deserialize, Deserializer, Serialize};

use crate::account::Routing;
use crate::marks::Dmarc;

/// Every mail server of Cloudflare is under this name.
const CLOUDFLARE_MX: &str = ".mx.cloudflare.net";
const CLOUDFLARE_SPF: &str = "include:_spf.mx.cloudflare.net";
const CLOUDFLARE_STS: &str = "_mta-sts.mx.cloudflare.net";
/// The service of the JMAP session, below the domain (RFC 8620 §2.2).
const JMAP: &str = "_jmap._tcp";

/// A DNS record, with its name in lower case and its text as a resolver gives it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Record {
    /// "MX", "TXT", …
    pub kind: String,
    pub name: String,
    /// Of an SRV record: the weight, the port and the target.
    pub content: String,
    /// Of an MX or SRV record.
    pub priority: Option<u16>,
    /// Cloudflare's own servers answer for the name, and they take no mail for it.
    #[serde(skip)]
    pub(crate) proxied: bool,
}

/// A record as Cloudflare's calls give it.
#[derive(Debug, Deserialize)]
pub(crate) struct Given {
    #[serde(rename = "type")]
    kind: String,
    name: String,
    #[serde(default)]
    content: String,
    #[serde(default, deserialize_with = "whole")]
    priority: Option<u16>,
    #[serde(default)]
    proxied: Option<bool>,
}

/// The schema says "number": `30` and `30.0` are the same priority.
fn whole<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u16>, D::Error> {
    let number: Option<f64> = Option::deserialize(deserializer)?;
    Ok(number.map(|n| n as u16))
}

impl Given {
    /// `@` and a name without the domain are names in `domain`.
    pub fn record(self, domain: &str) -> Record {
        let name = self.name.trim_end_matches('.').to_ascii_lowercase();
        let name = if name == "@" || name.is_empty() {
            domain.to_owned()
        } else if name == domain || name.ends_with(&format!(".{domain}")) {
            name
        } else {
            format!("{name}.{domain}")
        };
        let kind = self.kind.to_ascii_uppercase();
        let content = match kind.as_str() {
            "TXT" => unquoted(&self.content),
            // Its parts, with any space between them.
            "SRV" => {
                let parts: Vec<&str> = self.content.split_whitespace().collect();
                host(&parts.join(" "))
            }
            _ => host(&self.content),
        };
        Record {
            priority: self.priority.filter(|_| kind == "MX" || kind == "SRV"),
            proxied: self.proxied.unwrap_or_default(),
            kind,
            name,
            content,
        }
    }
}

/// A host name, also as the end of a text, in one form.
fn host(content: &str) -> String {
    content.trim_end_matches('.').to_ascii_lowercase()
}

/// The text of a TXT record: its quoted parts are one text (RFC 7208 §3.3).
fn unquoted(content: &str) -> String {
    let content = content.trim();
    if !content.starts_with('"') {
        return content.to_owned();
    }
    let (mut out, mut inside) = (String::new(), false);
    let mut chars = content.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => inside = !inside,
            '\\' if inside => out.extend(chars.next()),
            c if inside => out.push(c),
            _ => {}
        }
    }
    out
}

/// The records of one domain.
pub(crate) struct Dns<'a> {
    pub domain: &'a str,
    pub records: &'a [Record],
}

impl Dns<'_> {
    fn at<'a>(&'a self, name: &'a str, kind: &'a str) -> impl Iterator<Item = &'a Record> + 'a {
        self.records
            .iter()
            .filter(move |r| r.name == name && r.kind == kind)
    }

    fn under(&self, label: &str) -> String {
        format!("{label}.{}", self.domain)
    }

    /// The same record is there. A mail server counts with any priority.
    pub fn has(&self, record: &Record) -> bool {
        self.at(&record.name, &record.kind)
            .any(|r| r.content == record.content)
    }

    /// Each of these records is there, as it was added.
    pub fn has_whole(&self, records: &[Record]) -> bool {
        !records.is_empty() && records.iter().all(|r| self.has(r))
    }

    /// The records of Email Routing are as Cloudflare added them. It takes away also one that the
    /// person changed since to lead to another provider, and with it the mail of the domain.
    pub fn routes_as_added(&self, routing: &Routing) -> bool {
        self.has_whole(&routing.needed) && self.foreign_mx().is_empty()
    }

    /// The mail servers of the domain that are not Cloudflare's.
    pub fn foreign_mx(&self) -> Vec<String> {
        self.at(self.domain, "MX")
            .filter(|r| !is_cloudflare_mx(&r.content))
            .map(|r| r.content.clone())
            .collect()
    }

    /// The addresses that get the mail of a domain without MX records (RFC 5321 §5.1).
    pub fn mail_at_address(&self) -> Vec<String> {
        if self.at(self.domain, "MX").next().is_some() {
            return Vec::new();
        }
        ["A", "AAAA", "CNAME"]
            .into_iter()
            .flat_map(|kind| self.at(self.domain, kind))
            .filter(|r| !r.proxied)
            .map(|r| r.content.clone())
            .collect()
    }

    /// The SPF records of the domain itself.
    pub fn root_spf(&self) -> Vec<&Record> {
        self.at(self.domain, "TXT")
            .filter(|r| is_spf(&r.content))
            .collect()
    }

    /// The DMARC records. A CNAME is one too: the policy is then at another name, and a record of
    /// ours cannot be beside it. So are NS records, all together: the policy is then at another DNS
    /// service, and a record here would start to count on the day that they go.
    pub fn dmarc(&self) -> usize {
        let name = self.under("_dmarc");
        self.at(&name, "TXT")
            .filter(|r| is_policy(&r.content))
            .count()
            + self.at(&name, "CNAME").count()
            + usize::from(self.at(&name, "NS").next().is_some())
    }

    /// The domain says that it has an MTA-STS policy, and not Cloudflare's own.
    pub fn has_sts(&self) -> bool {
        let name = self.under("_mta-sts");
        self.at(&name, "TXT").next().is_some()
            || self.at(&name, "CNAME").any(|r| r.content != CLOUDFLARE_STS)
    }

    /// The domain says already where its JMAP service is, or that it is somewhere else (a CNAME). An
    /// NS record of `_tcp` counts too: the answer is then at another DNS service, and a record here
    /// would start to count on the day that it goes.
    pub fn has_jmap(&self) -> bool {
        let (name, above) = (self.under(JMAP), self.under("_tcp"));
        self.records
            .iter()
            .any(|r| r.name == name || (r.name == above && r.kind == "NS"))
    }

    /// The records that show another service that sends mail of this domain, or that can hide
    /// one: a strict DMARC policy can stop that mail.
    pub fn other_senders(&self) -> Vec<String> {
        let dkim = self.under("_domainkey");
        let sends = |r: &Record| match r.kind.as_str() {
            "MX" => !is_cloudflare_mx(&r.content),
            "TXT" if is_spf(&r.content) => has_other_sender(&r.content),
            // A key, or the name of one. A subdomain has its own keys.
            "TXT" | "CNAME" => r
                .name
                .split_once("._domainkey.")
                .is_some_and(|(selector, _)| !is_cloudflare_selector(selector)),
            // All the keys, or a whole subdomain, are at another DNS service. The policy counts
            // there too, and Hyperbox cannot see who sends. No mail has a name with `_`.
            "NS" => r.name == dkim || (r.name != self.domain && !r.name.contains('_')),
            _ => false,
        };
        let mut found: Vec<String> = self
            .records
            .iter()
            .filter(|r| sends(r))
            .map(|r| format!("{} {}", r.kind, r.name))
            .collect();
        found.sort();
        found.dedup();
        found
    }
}

pub(crate) fn is_cloudflare_mx(host: &str) -> bool {
    host.ends_with(CLOUDFLARE_MX)
}

/// The text of a DMARC record. It can have spaces around the `=` (RFC 7489 §6.4).
fn is_policy(text: &str) -> bool {
    let start: String = text.split_whitespace().collect();
    start.to_ascii_lowercase().starts_with("v=dmarc1")
}

pub(crate) fn is_spf(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text == "v=spf1" || text.starts_with("v=spf1 ")
}

/// The SPF record already allows Email Routing.
pub(crate) fn has_cloudflare_spf(text: &str) -> bool {
    text.to_ascii_lowercase()
        .split_whitespace()
        .any(|term| term.trim_start_matches('+') == CLOUDFLARE_SPF)
}

/// The SPF record allows somebody who is not Cloudflare.
fn has_other_sender(text: &str) -> bool {
    text.to_ascii_lowercase()
        .split_whitespace()
        .skip(1)
        .map(|term| term.trim_start_matches(['+', '-', '~', '?']))
        .any(|term| term != "all" && term != CLOUDFLARE_SPF && !term.starts_with("exp="))
}

/// `cf-bounce` is the key of Email Sending, `cf2024-1` one of Email Routing.
fn is_cloudflare_selector(selector: &str) -> bool {
    let routing = selector.strip_prefix("cf").is_some_and(|rest| {
        rest.split_once('-').is_some_and(|(year, number)| {
            year.len() == 4 && [year, number].iter().all(|n| n.parse::<u16>().is_ok())
        })
    });
    selector == "cf-bounce" || routing
}

/// The DMARC record of a set-up. Hyperbox adds [`Dmarc::None`] itself, when another service sends mail
/// of the domain.
pub(crate) fn dmarc(domain: &str, kind: Dmarc) -> Record {
    let content = match kind {
        Dmarc::None => "v=DMARC1; p=none;",
        Dmarc::Reject => "v=DMARC1; p=reject;",
    };
    Record {
        kind: "TXT".into(),
        name: format!("_dmarc.{domain}"),
        content: content.into(),
        priority: None,
        proxied: false,
    }
}

/// Where a service answers: the parts of an SRV record (RFC 2782).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Service {
    pub name: String,
    pub priority: u16,
    pub weight: u16,
    pub port: u16,
    pub target: String,
}

/// With this record a mail app finds the mailbox on `host` from the address alone.
pub(crate) fn jmap(domain: &str, host: &str) -> Service {
    Service {
        name: format!("{JMAP}.{domain}"),
        priority: 0,
        weight: 1,
        port: 443,
        target: host.to_owned(),
    }
}

impl Service {
    /// The record as the lists of Cloudflare give it.
    pub fn record(&self) -> Record {
        Record {
            kind: "SRV".into(),
            name: self.name.clone(),
            content: format!("{} {} {}", self.weight, self.port, self.target),
            priority: Some(self.priority),
            proxied: false,
        }
    }
}

pub(crate) fn is_dmarc(record: &Record, domain: &str) -> bool {
    record.kind == "TXT" && record.name == format!("_dmarc.{domain}")
}

/// An MTA-STS policy, as its fields (RFC 8461 §3.2).
pub(crate) struct StsPolicy(Vec<(String, String)>);

impl StsPolicy {
    /// `None` for a text that is no policy.
    pub fn parse(text: &str) -> Option<Self> {
        let fields = text
            .lines()
            .filter_map(|line| line.split_once(':'))
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_ascii_lowercase()))
            .collect();
        let policy = Self(fields);
        (policy.value("version") == Some("stsv1")).then_some(policy)
    }

    fn value(&self, name: &str) -> Option<&str> {
        let field = self.0.iter().find(|(k, _)| k == name);
        field.map(|(_, v)| v.as_str())
    }

    /// It does not allow each of `hosts`, Cloudflare's servers for the domain (RFC 8461 §4.1).
    pub fn stops_cloudflare(&self, hosts: &[&str]) -> bool {
        // `*.` stands for one label.
        let allows = |pattern: &str, host: &str| match pattern.strip_prefix("*.") {
            Some(under) => host.split_once('.').is_some_and(|(_, rest)| rest == under),
            None => host == pattern,
        };
        let to_cloudflare = hosts
            .iter()
            .all(|host| self.0.iter().any(|(k, v)| k == "mx" && allows(v, host)));
        !matches!(self.value("mode"), Some("testing" | "none")) && !to_cloudflare
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(kind: &str, name: &str, content: &str) -> Record {
        Given {
            kind: kind.into(),
            name: name.into(),
            content: content.into(),
            priority: None,
            proxied: None,
        }
        .record("example.com")
    }

    fn senders(records: &[Record]) -> Vec<String> {
        Dns {
            domain: "example.com",
            records,
        }
        .other_senders()
    }

    #[test]
    fn a_record_reads_the_same_in_each_form() {
        let quoted = record(
            "txt",
            "Example.com.",
            r#""v=spf1 " "include:_spf.mx.cloudflare.net ~all""#,
        );
        assert_eq!(
            quoted,
            record("TXT", "@", "v=spf1 include:_spf.mx.cloudflare.net ~all")
        );
        assert_eq!(record("TXT", "_dmarc", "x").name, "_dmarc.example.com");
        assert_eq!(
            record("TXT", "notexample.com", "x").name,
            "notexample.com.example.com"
        );
        assert_eq!(record("TXT", "a", r#""say \"hi\"""#).content, r#"say "hi""#);
        assert_eq!(
            record("MX", "@", "Route1.MX.cloudflare.net.").content,
            "route1.mx.cloudflare.net"
        );
        let service = jmap("example.com", "mail.example.net").record();
        assert_eq!(service.content, "1 443 mail.example.net");
        for content in ["1 443 mail.example.net", "1\t443\tMail.example.net."] {
            let given = Given {
                kind: "SRV".into(),
                name: "_jmap._tcp".into(),
                content: content.into(),
                priority: Some(0),
                proxied: Some(false),
            };
            assert_eq!(given.record("example.com"), service);
        }
        let given: Given =
            serde_json::from_str(r#"{"type":"MX","name":"@","content":"a","priority":30.0}"#)
                .unwrap();
        assert_eq!(given.record("example.com").priority, Some(30));
        // Half a quote, or nothing, is no reason to stop.
        for odd in ["\"", "\"a", "\"\\", ""] {
            record("TXT", "@", odd);
        }
    }

    #[test]
    fn cloudflares_own_records_are_no_other_sender() {
        let own = [
            record("MX", "@", "route1.mx.cloudflare.net"),
            record("MX", "cf-bounce", "route2.mx.cloudflare.net"),
            record("TXT", "@", "v=spf1 include:_spf.mx.cloudflare.net ~all"),
            record(
                "TXT",
                "cf-bounce",
                "v=spf1 include:_spf.mx.cloudflare.net ~all",
            ),
            record("TXT", "cf-bounce._domainkey", "v=DKIM1; p=abc"),
            record("TXT", "cf2024-1._domainkey", "v=DKIM1; p=abc"),
            record("TXT", "@", "site-verification=1"),
            record("TXT", "old", "v=spf1 -all"),
            record("A", "www", "192.0.2.1"),
            record("NS", "@", "ns1.example.net"),
            record("NS", "_acme-challenge", "ns1.example.net"),
        ];
        assert_eq!(senders(&own), Vec::<String>::new());
    }

    #[test]
    fn each_sign_of_another_sender_is_seen() {
        for (kind, name, content) in [
            (
                "TXT",
                "@",
                "v=spf1 include:_spf.mx.cloudflare.net include:_spf.example.net ~all",
            ),
            ("TXT", "@", "v=spf1 ip4:192.0.2.1 -all"),
            ("TXT", "@", "v=spf1 redirect=_spf.example.net"),
            ("TXT", "send", "V=SPF1 include:mail.example.net ~all"),
            ("TXT", "s1._domainkey", "v=DKIM1; p=abc"),
            ("TXT", "cf2024-x._domainkey", "v=DKIM1; p=abc"),
            ("CNAME", "k2._domainkey", "dkim2.example.net"),
            ("CNAME", "k2._domainkey.news", "dkim2.example.net"),
            ("MX", "send", "feedback.example.net"),
            ("MX", "@", "mx.cloudflare.net.example.org"),
            ("NS", "_domainkey", "ns1.example.net"),
            ("NS", "news", "ns1.example.net"),
        ] {
            let found = senders(&[record(kind, name, content)]);
            assert_eq!(found.len(), 1, "{kind} {name} {content}");
        }
    }

    #[test]
    fn a_dmarc_policy_is_seen_in_each_form() {
        let count = |records: &[Record]| {
            Dns {
                domain: "example.com",
                records,
            }
            .dmarc()
        };
        assert_eq!(count(&[]), 0);
        assert_eq!(count(&[record("TXT", "_dmarc", "\"V=DMARC1; p=none\"")]), 1);
        assert_eq!(count(&[record("CNAME", "_dmarc", "x.example.net")]), 1);
        assert_eq!(count(&[record("TXT", "_dmarc", "v = DMARC1; p=none")]), 1);
        let servers = ["ns1.example.net", "ns2.example.net"].map(|ns| record("NS", "_dmarc", ns));
        assert_eq!(count(&servers), 1);
        assert_eq!(count(&[record("TXT", "_dmarc", "hello")]), 0);
        assert_eq!(count(&[record("TXT", "_dmarc.sub", "v=DMARC1; p=none")]), 0);
    }

    #[test]
    fn a_jmap_service_of_the_domain_is_seen_in_each_form() {
        let has = |kind, name| {
            Dns {
                domain: "example.com",
                records: &[record(kind, name, "x.example.net")],
            }
            .has_jmap()
        };
        assert!(has("SRV", "_jmap._tcp") && has("CNAME", "_jmap._tcp") && has("NS", "_tcp"));
        // Another service, and the service of another domain.
        assert!(!has("SRV", "_imaps._tcp") && !has("SRV", "_jmap._tcp.sub"));
        assert!(!has("NS", "@") && !has("NS", "sub"));
    }

    #[test]
    fn only_a_policy_that_lets_cloudflare_in_is_no_obstacle() {
        let policy = |mode: &str, mx: &str| {
            format!("version: STSv1\r\nmode: {mode}\r\nmx: {mx}\r\nmax_age: 604800\r\n")
        };
        let each = |routes: &[&str]| -> String {
            let line = |route| format!("mx: {route}.mx.cloudflare.net\n");
            let lines: String = routes.iter().map(line).collect();
            format!("version: STSv1\nmode: enforce\n{lines}max_age: 604800\n")
        };
        let hosts = ["route1.mx.cloudflare.net", "route2.mx.cloudflare.net"];
        for (text, stops) in [
            (policy("enforce", "mx.example.net"), Some(true)),
            (policy("testing", "mx.example.net"), Some(false)),
            (policy("none", "mx.example.net"), Some(false)),
            (policy("enforce", "*.mx.cloudflare.net"), Some(false)),
            (policy("enforce", "*.cloudflare.net"), Some(true)),
            (each(&["route1", "route2"]), Some(false)),
            (each(&["route1"]), Some(true)),
            (policy("odd", "mx.example.net"), Some(true)),
            ("<html>".into(), None),
            (String::new(), None),
        ] {
            let found = StsPolicy::parse(&text).map(|p| p.stops_cloudflare(&hosts));
            assert_eq!(found, stops, "{text:?}");
        }
    }

    #[test]
    fn a_merged_spf_record_allows_email_routing() {
        assert!(has_cloudflare_spf(
            "v=spf1 a +include:_spf.mx.cloudflare.net ~all"
        ));
        assert!(!has_cloudflare_spf(
            "v=spf1 include:_spf.mx.cloudflare.net.example.org ~all"
        ));
        assert!(!has_cloudflare_spf(
            "v=spf1 -include:_spf.mx.cloudflare.net ~all"
        ));
        assert!(!is_spf("v=spf10 a"));
    }
}
