//! The account list of an export: a plain text file that tells the person how to add each
//! account to another app. It holds no password, token or key.

use hyperbox_core::contract::model::{Endpoint, Security};

/// One account, as the export lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub address: String,
    pub kind: ListedKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListedKind {
    /// Sign in with Google in the other app.
    Google,
    /// Sign in with Microsoft in the other app.
    Microsoft,
    Imap {
        imap: Endpoint,
        smtp: Option<Endpoint>,
    },
    /// Mail only on this computer: it is in the mail files of the export.
    Local,
}

/// The list as text with LF line ends.
pub fn write(accounts: &[Listed]) -> String {
    let mut out = String::from(
        "Hyperbox accounts\n=================\n\n\
         This file has no passwords. Sign in again when you add an account to another app.\n",
    );
    for account in accounts {
        out.push('\n');
        let title = if account.name.trim().is_empty() || account.name == account.address {
            account.address.clone()
        } else {
            format!("{} ({})", account.name.trim(), account.address)
        };
        out.push_str(&title);
        out.push('\n');
        match &account.kind {
            ListedKind::Google => {
                out.push_str(
                    "  Kind: Google. In the other app, add a Google account and sign in.\n",
                );
            }
            ListedKind::Microsoft => {
                out.push_str(
                    "  Kind: Microsoft. In the other app, add a Microsoft account and sign in.\n",
                );
            }
            ListedKind::Imap { imap, smtp } => {
                out.push_str("  Kind: IMAP and SMTP.\n");
                out.push_str(&server("Incoming (IMAP)", imap));
                match smtp {
                    Some(smtp) => out.push_str(&server("Outgoing (SMTP)", smtp)),
                    None => out.push_str("  Outgoing (SMTP): none\n"),
                }
            }
            ListedKind::Local => {
                out.push_str(
                    "  Kind: on this computer. Its mail is in the Mail folder of this export.\n",
                );
            }
        }
    }
    out
}

fn server(label: &str, endpoint: &Endpoint) -> String {
    let security = match endpoint.security {
        Security::Tls => "SSL/TLS",
        Security::StartTls => "STARTTLS",
    };
    format!(
        "  {label}: {}, port {}, {security}, user name {}\n",
        one_line(&endpoint.host),
        endpoint.port,
        one_line(&endpoint.user)
    )
}

/// A value on one line: a line break in a stored value cannot make lines of its own.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_every_kind() {
        let text = write(&[
            Listed {
                name: "Work".into(),
                address: "ana@example.com".into(),
                kind: ListedKind::Imap {
                    imap: Endpoint {
                        host: "imap.example.com".into(),
                        port: 993,
                        security: Security::Tls,
                        user: "ana\nX".into(),
                    },
                    smtp: Some(Endpoint {
                        host: "smtp.example.com".into(),
                        port: 587,
                        security: Security::StartTls,
                        user: "ana".into(),
                    }),
                },
            },
            Listed {
                name: String::new(),
                address: "ana@example.org".into(),
                kind: ListedKind::Google,
            },
        ]);
        assert!(text.contains("Work (ana@example.com)\n"));
        assert!(
            text.contains(
                "  Incoming (IMAP): imap.example.com, port 993, SSL/TLS, user name ana X\n"
            )
        );
        assert!(text.contains("  Outgoing (SMTP): smtp.example.com, port 587, STARTTLS"));
        assert!(text.contains("ana@example.org\n  Kind: Google."));
    }
}
