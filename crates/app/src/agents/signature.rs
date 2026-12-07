//! The signature tools (`get_signatures`, `set_signature`) on the model of docs/adr/0025: an agent
//! reads and changes a signature as the signature window does, so a designed signature stays
//! designed when an agent changes its fields, its colour or its switches.

use hyperbox_core::contract::model::Account;
use hyperbox_mcp::host::SignatureInput;
use hyperbox_signature::{
    Accent, Builtin, Design, Link, Policy, Signature, StoredError, href, sanitize, text_part,
};
use serde_json::{Value, json};

use crate::compose::rich::Rich;
use crate::compose::sender;
use crate::signature_editor::edit;

/// The longest field an agent may give, in characters.
const MAX_FIELD: usize = 200;
/// The most links a signature takes from an agent.
const MAX_LINKS: usize = 12;

/// One address's signature as `get_signatures` gives it, or null.
pub(crate) fn read(account: &Account, address: &str) -> Value {
    let Some(stored) = sender::stored_signature(account, address) else {
        return Value::Null;
    };
    let Some(sends) = sender::sending(stored) else {
        return Value::Null;
    };
    let flag = |key: &str| stored.get(key).and_then(Value::as_bool).unwrap_or(true);
    let mut out = json!({
        "text": sends.text,
        "html": sends.html,
        "for_new": flag("forNew"),
        "for_replies": flag("forReplies"),
        "above_quote": flag("aboveQuote"),
    });
    if let Ok(sig) = Signature::from_stored(stored) {
        let f = &sig.fields;
        let links: Vec<Value> = f
            .links
            .iter()
            .map(|l| json!({"url": l.url, "label": l.label}))
            .collect();
        let extra = json!({
            "design": String::from(sig.design),
            "fields": {
                "name": f.name, "title": f.title, "company": f.company, "phone": f.phone,
                "links": links,
                "logo": f.logo.as_ref().map(|l| json!({"url": l.url, "size": l.size})),
            },
            "accent": String::from(sig.accent),
            "link_style": sig.link_style,
        });
        if let (Some(out), Some(extra)) = (out.as_object_mut(), extra.as_object()) {
            out.extend(extra.clone());
        }
    }
    out
}

/// The signature after the change `input` asks for, starting from `before` (the stored form, of
/// either form). None removes it. `Err` says why, for the agent. `name` starts a new one.
pub(crate) fn apply(
    before: Option<&Value>,
    input: &SignatureInput,
    name: &str,
    address: &str,
) -> Result<Option<Signature>, String> {
    if input.remove {
        return Ok(None);
    }
    let mut sig = match before.map(Signature::from_stored) {
        Some(Ok(sig)) => sig,
        Some(Err(StoredError::Newer)) => {
            return Err("A newer Hyperbox saved this signature. Change it in that version.".into());
        }
        Some(Err(StoredError::Invalid)) | None => edit::start(name, address),
    };
    // Own HTML or text: the person's own design (Custom), through the sanitizer.
    let own = match (&input.text, &input.html) {
        (Some(text), _) => Some(Rich::from_text(text).editor_html()),
        (None, Some(html)) => Some(html.clone()),
        (None, None) => None,
    };
    if let Some(own) = own {
        let clean = sanitize(&own, &Policy::default()).map_err(|e| e.to_string())?;
        if Rich::parse(&clean.html).text().trim().is_empty() {
            return Ok(None);
        }
        sig.design = Design::Custom;
        sig.html = clean.html;
    }
    if let Some(design) = input.design.as_deref() {
        sig.design = Design::Builtin(match design {
            "plain" => Builtin::Plain,
            "side" => Builtin::Side,
            "top" => Builtin::Top,
            _ => return Err("design must be plain, side or top.".into()),
        });
        sig.html.clear();
    }
    if let Some(fields) = &input.fields {
        set_fields(&mut sig, fields)?;
    }
    if let Some(accent) = input.accent.as_deref() {
        sig.accent = Accent::parse(accent).ok_or(
            "accent must be indigo, blue, teal, green, amber, rose or a colour as #rrggbb.",
        )?;
    }
    if let Some(style) = input.link_style.as_deref() {
        sig.link_style =
            edit::parse_style(style).ok_or("link_style must be icons, words or both.")?;
    }
    if let Some(size) = input.logo_size.as_deref() {
        let size = edit::parse_size(size).ok_or("logo_size must be s, m or l.")?;
        if let Some(logo) = sig.fields.logo.as_mut() {
            logo.size = size;
        }
    }
    if let Some(v) = input.for_new {
        sig.for_new = v;
    }
    if let Some(v) = input.for_replies {
        sig.for_replies = v;
    }
    if let Some(v) = input.above_quote {
        sig.above_quote = v;
    }
    if sig.design != Design::Custom && sig.fields.name.trim().is_empty() {
        return Err("A designed signature needs a name: give fields.name.".into());
    }
    if text_part(&sig).trim().is_empty() {
        return Err("The signature has no text. Give fields, text or html.".into());
    }
    Ok(Some(sig))
}

fn set_fields(sig: &mut Signature, fields: &Value) -> Result<(), String> {
    let object = fields.as_object().ok_or("fields must be an object.")?;
    for key in ["name", "title", "company", "phone"] {
        match object.get(key) {
            None | Some(Value::Null) => {}
            Some(Value::String(text)) => {
                let text = text.trim();
                if text.chars().count() > MAX_FIELD {
                    return Err(format!(
                        "fields.{key} is longer than {MAX_FIELD} characters."
                    ));
                }
                edit::set_field(sig, key, text);
            }
            Some(_) => return Err(format!("fields.{key} must be text.")),
        }
    }
    let Some(links) = object.get("links").filter(|v| !v.is_null()) else {
        return Ok(());
    };
    let links = links.as_array().ok_or("fields.links must be a list.")?;
    if links.len() > MAX_LINKS {
        return Err(format!("A signature takes at most {MAX_LINKS} links."));
    }
    let mut out = Vec::new();
    for link in links {
        let url = link
            .get("url")
            .and_then(Value::as_str)
            .map(str::trim)
            .ok_or("Each link needs a url.")?;
        if url.chars().count() > MAX_FIELD || href(url).is_none() {
            return Err(format!(
                "“{url}” is not a link Hyperbox can send: use http, https, mailto or tel."
            ));
        }
        let label = match link.get("label") {
            None | Some(Value::Null) => None,
            Some(Value::String(l)) if l.chars().count() <= MAX_FIELD => {
                Some(l.trim().to_owned()).filter(|l| !l.is_empty())
            }
            Some(_) => return Err("A link label must be text of at most 200 characters.".into()),
        };
        out.push(Link {
            url: url.to_owned(),
            label,
        });
    }
    sig.fields.links = out;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn designed() -> Value {
        json!({
            "v": 2, "design": "side", "accent": "teal",
            "fields": { "name": "Lina Haddad", "company": "Acme", "title": "Head of Design" },
            "forReplies": false, "mail": "<div>old</div>",
        })
    }

    fn input() -> SignatureInput {
        SignatureInput::default()
    }

    #[test]
    fn switches_and_fields_keep_a_designed_signature_designed() {
        let before = designed();
        let sig = apply(
            Some(&before),
            &SignatureInput {
                above_quote: Some(false),
                ..input()
            },
            "",
            "lina@acme.example.com",
        )
        .unwrap()
        .unwrap();
        assert_eq!(sig.design, Design::Builtin(Builtin::Side));
        assert!(!sig.above_quote && !sig.for_replies);
        let sig = apply(
            Some(&before),
            &SignatureInput {
                fields: Some(
                    json!({"title": "Design lead", "links": [{"url": "github.com/lina"}]}),
                ),
                accent: Some("#2f8f5b".into()),
                link_style: Some("both".into()),
                ..input()
            },
            "",
            "lina@acme.example.com",
        )
        .unwrap()
        .unwrap();
        assert_eq!(sig.design, Design::Builtin(Builtin::Side));
        assert_eq!(sig.fields.title, "Design lead");
        assert_eq!(sig.fields.name, "Lina Haddad");
        assert_eq!(sig.fields.links[0].url, "github.com/lina");
        assert_eq!(String::from(sig.accent), "#2f8f5b");
    }

    #[test]
    fn own_html_goes_through_the_sanitizer_and_empty_text_removes() {
        let sig = apply(
            Some(&designed()),
            &SignatureInput {
                html: Some(
                    "<b>Lina</b><script>x()</script><img src=\"https://evil.example.com/p.gif\">"
                        .into(),
                ),
                ..input()
            },
            "",
            "lina@acme.example.com",
        )
        .unwrap()
        .unwrap();
        assert_eq!(sig.design, Design::Custom);
        assert!(sig.html.contains("<b>Lina</b>"));
        assert!(!sig.html.contains("script") && !sig.html.contains("evil"));
        let removed = apply(
            Some(&designed()),
            &SignatureInput {
                text: Some(" ".into()),
                ..input()
            },
            "",
            "lina@acme.example.com",
        )
        .unwrap();
        assert!(removed.is_none());
    }

    #[test]
    fn an_old_form_call_still_works() {
        // The first form, and a call with text and the three old switches.
        let first = json!({"html": "<p>Hossam</p>", "forNew": true});
        let sig = apply(
            Some(&first),
            &SignatureInput {
                text: Some("Hossam Ahmed\nHyperbox".into()),
                for_new: Some(false),
                for_replies: Some(true),
                above_quote: Some(false),
                ..input()
            },
            "",
            "me@example.com",
        )
        .unwrap()
        .unwrap();
        assert_eq!(sig.design, Design::Custom);
        assert_eq!(text_part(&sig), "Hossam Ahmed\nHyperbox");
        assert!(!sig.for_new && sig.for_replies && !sig.above_quote);
        // Only a switch on the first form: its HTML stays as it was.
        let sig = apply(
            Some(&first),
            &SignatureInput {
                for_replies: Some(false),
                ..input()
            },
            "",
            "me@example.com",
        )
        .unwrap()
        .unwrap();
        assert_eq!(sig.html, "<p>Hossam</p>");
    }

    #[test]
    fn bad_values_are_refused_with_the_next_step() {
        for change in [
            SignatureInput {
                design: Some("hologram".into()),
                ..input()
            },
            SignatureInput {
                accent: Some("red".into()),
                ..input()
            },
            SignatureInput {
                fields: Some(json!({"links": [{"url": "javascript:alert(1)"}]})),
                ..input()
            },
            SignatureInput {
                fields: Some(json!({"name": "x".repeat(201)})),
                ..input()
            },
            SignatureInput {
                fields: Some(json!({"name": ""})),
                ..input()
            },
        ] {
            let error = apply(Some(&designed()), &change, "", "me@example.com").unwrap_err();
            assert!(error.ends_with('.'), "{error}");
        }
        assert!(
            apply(
                Some(&json!({"v": 9})),
                &SignatureInput {
                    for_replies: Some(true),
                    ..input()
                },
                "",
                "me@example.com"
            )
            .is_err(),
            "a newer form is never written over"
        );
    }

    #[test]
    fn a_new_signature_starts_from_the_name() {
        let sig = apply(
            None,
            &SignatureInput {
                fields: Some(json!({"title": "Founder"})),
                ..input()
            },
            "Lina Haddad",
            "lina@acme.example.com",
        )
        .unwrap()
        .unwrap();
        assert_eq!(sig.design, Design::Builtin(Builtin::Plain));
        assert_eq!(sig.fields.name, "Lina Haddad");
        assert_eq!(sig.fields.title, "Founder");
    }
}
