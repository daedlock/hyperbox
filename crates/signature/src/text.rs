//! The signature's text/plain form, for the mail's text part.

use crate::html::{self, Node};
use crate::links;
use crate::model::{Design, Signature};
use crate::render::html_text;

/// The signature as plain lines: the name, "title · company", the phone, then one line per
/// link ("acme.example.com", "LinkedIn: https://linkedin.com/in/lina"). An own design gives
/// the text of its HTML; an AI design adds the text outside its field parts (a notice, a quote)
/// after the fields. Without the `-- ` line: the composer adds it.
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
    if sig.design == Design::Ai {
        lines.push(unmarked_text(&sig.html));
    }
    lines.retain(|l| !l.is_empty());
    lines.join("\n")
}

/// The text of an HTML outside its `data-hb` parts: what the fields do not already say.
fn unmarked_text(input: &str) -> String {
    fn strip(nodes: &mut Vec<Node>) {
        nodes.retain_mut(|node| match node {
            Node::Element(e) if e.attr("data-hb").is_some() => false,
            Node::Element(e) => {
                strip(&mut e.children);
                true
            }
            Node::Text(_) => true,
        });
    }
    let mut nodes = html::parse(input);
    strip(&mut nodes);
    html::plain_text(&nodes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Builtin, Link};
    use crate::render::tests::lina;

    #[test]
    fn an_ai_design_keeps_its_own_content() {
        let mut sig = lina(Builtin::Side);
        sig.design = Design::Ai;
        sig.html = "<table><tr><td><div data-hb=\"name\">Lina Haddad</div><div data-hb=\"links\"><a href=\"https://x\">x</a></div></td></tr></table><p>This message is confidential.</p>".into();
        let text = text_part(&sig);
        assert!(text.starts_with("Lina Haddad\n"), "{text}");
        assert!(text.ends_with("\nThis message is confidential."), "{text}");
        assert_eq!(text.matches("Lina Haddad").count(), 1, "{text}");
    }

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
