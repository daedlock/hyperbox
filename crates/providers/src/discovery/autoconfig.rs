//! Thunderbird autoconfig files (`clientConfig` v1.1), from the domain or from the ISPDB.
//! The file is untrusted: plain-text servers, bad host names and unknown placeholders are
//! refused. Entries that sign in with OAuth only are kept (docs/adr/0016 D8).

use hyperbox_core::contract::model::{CredentialRef, Endpoint, GrantId, Security};
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::{domain_of, is_host, local_part};

/// The first IMAP and SMTP pair of one provider in the file that shares a login and a sign-in.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Settings {
    pub mail: Endpoint,
    pub submit: Endpoint,
    /// The sign-ins both servers take, in the file's order.
    pub auth: Vec<CredentialRef>,
}

#[derive(Default)]
struct Entry {
    hostname: String,
    port: String,
    socket: String,
    username: String,
    auth: Vec<String>,
}

impl Entry {
    fn server(&self, address: &str) -> Option<(String, u16, Security)> {
        let security = match self.socket.as_str() {
            "SSL" => Security::Tls,
            "STARTTLS" => Security::StartTls,
            // Plain text is never used.
            _ => return None,
        };
        let host = expand(&self.hostname, address)?.to_ascii_lowercase();
        let port: u16 = self.port.parse().ok().filter(|&p| p > 0)?;
        is_host(&host).then_some((host, port, security))
    }

    /// The sign-ins Hyperbox can do here: a password (LOGIN or SASL PLAIN inside TLS) or OAuth.
    /// No `authentication` element means a password.
    fn methods(&self) -> Vec<CredentialRef> {
        if self.auth.is_empty() {
            return vec![CredentialRef::Password];
        }
        let mut methods = Vec::new();
        for auth in &self.auth {
            let method = match auth.as_str() {
                "password-cleartext" | "plain" => CredentialRef::Password,
                "OAuth2" => CredentialRef::OAuth {
                    grant: GrantId::Mail,
                },
                _ => continue,
            };
            if !methods.contains(&method) {
                methods.push(method);
            }
        }
        methods
    }
}

fn expand(pattern: &str, address: &str) -> Option<String> {
    let mut value = String::new();
    let mut rest = pattern;
    while let Some((prefix, placeholder)) = rest.split_once('%') {
        value.push_str(prefix);
        let (key, tail) = placeholder.split_once('%')?;
        match key {
            "EMAILADDRESS" => value.push_str(address),
            "EMAILLOCALPART" => value.push_str(local_part(address)?),
            "EMAILDOMAIN" => value.push_str(&domain_of(address)?),
            _ => return None,
        }
        rest = tail;
    }
    value.push_str(rest);
    (!value.is_empty() && !value.chars().any(char::is_control)).then_some(value)
}

/// Choose a compatible pair within one provider, respecting the file's preference order.
fn pair(incoming: &[Entry], outgoing: &[Entry], address: &str) -> Option<Settings> {
    for candidate in incoming {
        let Some(((host, port, security), user)) = candidate
            .server(address)
            .zip(expand(&candidate.username, address))
        else {
            continue;
        };
        let methods = candidate.methods();
        for entry in outgoing {
            if !entry.username.is_empty()
                && expand(&entry.username, address).as_ref() != Some(&user)
            {
                continue;
            }
            let outgoing_methods = entry.methods();
            let auth: Vec<_> = methods
                .iter()
                .filter(|m| outgoing_methods.contains(m))
                .cloned()
                .collect();
            if auth.is_empty() {
                continue;
            }
            if let Some((smtp_host, smtp_port, smtp_security)) = entry.server(address) {
                return Some(Settings {
                    mail: Endpoint {
                        host,
                        port,
                        security,
                        user: user.clone(),
                    },
                    submit: Endpoint {
                        host: smtp_host,
                        port: smtp_port,
                        security: smtp_security,
                        user,
                    },
                    auth,
                });
            }
        }
    }
    None
}

/// Read compatible incoming and outgoing endpoints from a Thunderbird clientConfig file.
pub(super) fn parse(xml: &str, address: &str) -> Option<Settings> {
    let address = address.trim();
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut incoming = Vec::new();
    let mut outgoing = Vec::new();
    let mut provider = false;
    // The server element being read ("imap" or "smtp"), its fields, and the field being read.
    let mut current: Option<(&'static str, Entry)> = None;
    let mut field: Option<&'static str> = None;
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) => match e.name().as_ref() {
                b"emailProvider" => {
                    provider = true;
                    incoming.clear();
                    outgoing.clear();
                }
                b"incomingServer" | b"outgoingServer" if provider => {
                    let kind = e.try_get_attribute("type").ok().flatten().and_then(|a| {
                        a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                            .ok()
                            .map(|v| v.into_owned())
                    });
                    current = match kind.as_deref() {
                        Some("imap") if e.name().as_ref() == b"incomingServer" => {
                            Some(("imap", Entry::default()))
                        }
                        Some("smtp") if e.name().as_ref() == b"outgoingServer" => {
                            Some(("smtp", Entry::default()))
                        }
                        _ => None,
                    };
                }
                b"authentication" => {
                    if let Some((_, entry)) = current.as_mut() {
                        entry.auth.push(String::new());
                    }
                    field = Some("auth");
                }
                b"hostname" => field = Some("hostname"),
                b"port" => field = Some("port"),
                b"socketType" => field = Some("socket"),
                b"username" => field = Some("username"),
                _ => field = None,
            },
            Event::Text(t) => {
                if let (Some((_, entry)), Some(name)) = (current.as_mut(), field) {
                    let text = t.decode().ok()?;
                    let slot = match name {
                        "hostname" => &mut entry.hostname,
                        "port" => &mut entry.port,
                        "socket" => &mut entry.socket,
                        "auth" => entry.auth.last_mut()?,
                        _ => &mut entry.username,
                    };
                    slot.push_str(&text);
                }
            }
            // An entity in a value makes it unusable (no host name or port holds one).
            Event::GeneralRef(_) => {
                if let (Some((_, entry)), Some(_)) = (current.as_mut(), field) {
                    entry.hostname.push('&');
                    entry.username.push('%');
                }
            }
            Event::End(e) => match e.name().as_ref() {
                b"incomingServer" | b"outgoingServer" => {
                    match current.take() {
                        Some(("imap", entry)) => incoming.push(entry),
                        Some(("smtp", entry)) => outgoing.push(entry),
                        _ => {}
                    }
                    field = None;
                }
                b"emailProvider" => {
                    if let Some(settings) = pair(&incoming, &outgoing, address) {
                        return Some(settings);
                    }
                    provider = false;
                }
                _ => field = None,
            },
            Event::Eof => break,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
pub(super) const FILE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<clientConfig version="1.1">
  <emailProvider id="example.com">
    <domain>example.com</domain>
    <incomingServer type="pop3">
      <hostname>pop.example.com</hostname><port>995</port><socketType>SSL</socketType>
      <username>%EMAILADDRESS%</username>
    </incomingServer>
    <incomingServer type="imap">
      <hostname>plain.example.com</hostname><port>143</port><socketType>plain</socketType>
      <username>%EMAILADDRESS%</username>
    </incomingServer>
    <incomingServer type="imap">
      <hostname>IMAP.Example.com</hostname>
      <port>993</port>
      <socketType>SSL</socketType>
      <username>%EMAILLOCALPART%</username>
      <authentication>password-cleartext</authentication>
    </incomingServer>
    <outgoingServer type="smtp">
      <hostname>smtp.example.com</hostname>
      <port>587</port>
      <socketType>STARTTLS</socketType>
      <username>%EMAILLOCALPART%</username>
    </outgoingServer>
  </emailProvider>
</clientConfig>"#;

#[cfg(test)]
mod tests {
    use super::*;

    const OAUTH: CredentialRef = CredentialRef::OAuth {
        grant: GrantId::Mail,
    };

    #[test]
    fn takes_the_first_encrypted_imap_and_smtp_servers() {
        let s = parse(FILE, "lina@example.com").unwrap();
        assert_eq!(
            s.mail,
            Endpoint {
                host: "imap.example.com".into(),
                port: 993,
                security: Security::Tls,
                user: "lina".into(),
            }
        );
        assert_eq!(
            s.submit,
            Endpoint {
                host: "smtp.example.com".into(),
                port: 587,
                security: Security::StartTls,
                user: "lina".into(),
            }
        );
        assert_eq!(s.auth, [CredentialRef::Password]);
    }

    #[test]
    fn refuses_plain_text_bad_hosts_and_unknown_placeholders() {
        let only_plain = FILE.replace(
            "<socketType>SSL</socketType>\n      <username>%EMAILLOCALPART%",
            "<socketType>plain</socketType>\n      <username>%EMAILLOCALPART%",
        );
        assert!(parse(&only_plain, "lina@example.com").is_none());
        let bad_host = FILE.replace("IMAP.Example.com", "imap.example.com/evil");
        assert!(parse(&bad_host, "lina@example.com").is_none());
        let entity = FILE.replace("IMAP.Example.com", "imap&amp;.example.com");
        assert!(parse(&entity, "lina@example.com").is_none());
        let placeholder = FILE.replace("%EMAILLOCALPART%", "%REALNAME%");
        assert!(parse(&placeholder, "lina@example.com").is_none());
        let no_smtp = FILE.replace("type=\"smtp\"", "type=\"other\"");
        assert!(parse(&no_smtp, "lina@example.com").is_none());
        assert!(parse("<clientConfig", "lina@example.com").is_none());
    }

    /// OAuth-only entries are kept (Thunderbird drops them for a password client); a sign-in
    /// Hyperbox cannot do is not.
    #[test]
    fn keeps_oauth_only_entries() {
        let oauth = FILE.replace("password-cleartext", "OAuth2").replace(
            "<username>%EMAILLOCALPART%</username>\n    </outgoingServer>",
            "<username>%EMAILLOCALPART%</username><authentication>OAuth2</authentication>\n    </outgoingServer>",
        );
        assert_eq!(parse(&oauth, "lina@example.com").unwrap().auth, [OAUTH]);
        let both = oauth.replacen(
            "OAuth2</authentication>",
            "OAuth2</authentication><authentication>password-cleartext</authentication>",
            1,
        );
        // The SMTP server takes OAuth only: the pair shares only OAuth.
        assert_eq!(parse(&both, "lina@example.com").unwrap().auth, [OAUTH]);
        let ntlm = FILE.replace("password-cleartext", "NTLM");
        assert!(parse(&ntlm, "lina@example.com").is_none());
        // IMAP takes OAuth only and SMTP a password only: no common sign-in.
        let apart = FILE.replace("password-cleartext", "OAuth2");
        assert!(parse(&apart, "lina@example.com").is_none());
    }

    #[test]
    fn requires_a_shared_login() {
        let other_user = FILE.replace(
            "<socketType>STARTTLS</socketType>\n      <username>%EMAILLOCALPART%",
            "<socketType>STARTTLS</socketType>\n      <username>%EMAILADDRESS%",
        );
        assert!(parse(&other_user, "lina@example.com").is_none());
        let split_provider = FILE.replace(
            "<outgoingServer",
            "</emailProvider><emailProvider><outgoingServer",
        );
        assert!(parse(&split_provider, "lina@example.com").is_none());
        let alternative = other_user.replace("</emailProvider>", r#"<outgoingServer type="smtp"><hostname>smtp.%EMAILDOMAIN%</hostname><port>465</port><socketType>SSL</socketType><username>%EMAILLOCALPART%</username><authentication>password-cleartext</authentication></outgoingServer></emailProvider>"#);
        let settings = parse(&alternative, "lina@example.com").unwrap();
        assert_eq!(settings.submit.port, 465);
        assert_eq!(settings.submit.host, "smtp.example.com");
        assert_eq!(settings.mail.user, "lina");
    }

    #[test]
    fn survives_garbage_files() {
        for input in crate::address::fuzz_inputs(b"<>/=\"' &;%abcimapsmtpSL0123", 3000) {
            let _ = parse(&String::from_utf8_lossy(&input), "lina@example.com");
        }
        // Fragments of a real file, cut anywhere.
        for end in 0..FILE.len() {
            if FILE.is_char_boundary(end) {
                let _ = parse(&FILE[..end], "lina@example.com");
            }
        }
    }
}
