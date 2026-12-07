//! The signature's text/plain form, for the mail's text part.

use crate::links;
use crate::model::{Design, Signature};
use crate::render::html_text;

/// The signature as plain lines: the name, "title · company", the phone, then one line per
/// link ("acme.example.com", "LinkedIn: https://linkedin.com/in/lina"). An own design gives
/// the text of its HTML. Without the `-- ` line: the composer adds it.
pub fn text_part(sig: &Signature) -> String {
    if sig.design == Design::Custom {
        return html_text(&sig.html);
    }
    let f = &sig.fields;
    let role = [f.title.trim(), f.company.trim()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let mut lines = vec![f.name.trim().to_owned(), role, f.phone.trim().to_owned()];
    for link in &f.links {
        let Some(href) = links::href(&link.url) else {
            continue;
        };
        let plain = links::default_words(&link.url);
        let words = link
            .label
            .as_deref()
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .unwrap_or(&plain);
        let address = href.strip_prefix("https://").unwrap_or(&href);
        lines.push(if words == address || words == href {
            address.to_owned()
        } else {
            format!("{words}: {href}")
        });
    }
    lines.retain(|l| !l.is_empty());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Builtin, Link};
    use crate::render::tests::lina;

    #[test]
    fn lines_from_the_fields() {
        let mut sig = lina(Builtin::Side);
        sig.fields.links.push(Link {
            url: "cal.com/lina".into(),
            label: Some("Book 20 minutes".into()),
        });
        sig.fields.links.push(Link {
            url: "javascript:alert(1)".into(),
            label: None,
        });
        assert_eq!(
            text_part(&sig),
            "Lina Haddad\nHead of Design · Acme\n+1 555 0100\nacme.example.com\n\
             LinkedIn: https://linkedin.com/in/linahaddad\nBook 20 minutes: https://cal.com/lina"
        );
        sig.fields.title.clear();
        sig.fields.phone.clear();
        sig.fields.links.clear();
        assert_eq!(text_part(&sig), "Lina Haddad\nAcme");
    }

    #[test]
    fn own_design_gives_its_text() {
        let mut sig = lina(Builtin::Side);
        sig.design = Design::Custom;
        sig.html = "<div>Lina</div><div>Acme&nbsp;Inc</div>".into();
        assert_eq!(text_part(&sig), "Lina\nAcme Inc");
    }
}
