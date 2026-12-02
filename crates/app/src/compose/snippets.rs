//! Snippets: text the person saved (Settings › Compose › Snippets) to put in a message. A
//! snippet's text and subject can hold variables in braces, which the composer fills from the
//! message when it puts the snippet in: `{first_name}`, `{name}` and `{email}` of the first To
//! recipient, `{my_name}` and `{date}`. A variable with no value, and any other name in braces,
//! stays as it is written, so the person sees it; the checks before a send ask about it
//! (`placeholders`).

use std::collections::HashMap;

use super::rich::escape;

/// `template` with each `{name}` that has a non-empty value in `values` replaced by it. `html`:
/// the template is the editor's HTML, so a value goes in escaped.
pub fn fill(template: &str, values: &HashMap<String, String>, html: bool) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open..];
        match name_at(after).and_then(|name| {
            values
                .get(name)
                .map(|v| v.trim())
                .filter(|v| !v.is_empty())
                .map(|v| (name.len() + 2, v))
        }) {
            Some((taken, value)) => {
                out.push_str(&if html {
                    escape(value)
                } else {
                    value.to_string()
                });
                rest = &after[taken..];
            }
            None => {
                out.push('{');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The variable name of a `{name}` at the start of `text`: a lowercase letter, then lowercase
/// letters, digits or `_`.
fn name_at(text: &str) -> Option<&str> {
    let inner = text.strip_prefix('{')?;
    let end = inner.find('}')?;
    let name = &inner[..end];
    let mut chars = name.chars();
    (chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'))
    .then_some(name)
}

/// The placeholders still in `text` (`{first_name}`), each once, in their order.
pub fn placeholders(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (at, _) in text.match_indices('{') {
        if let Some(name) = name_at(&text[at..]) {
            let placeholder = format!("{{{name}}}");
            if !out.contains(&placeholder) {
                out.push(placeholder);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> HashMap<String, String> {
        [
            ("first_name", "Lina"),
            ("name", "Lina <Haddad> & Co"),
            ("email", "lina@example.com"),
            ("my_name", "  "),
            ("date", "2 December 2026"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
    }

    #[test]
    fn known_variables_are_filled_and_others_stay_as_written() {
        let filled = fill(
            "<p>Hi {first_name}, from {my_name} on {date}. {company} {Name} {first name} {{email}} {</p>",
            &values(),
            true,
        );
        assert_eq!(
            filled,
            "<p>Hi Lina, from {my_name} on 2 December 2026. {company} {Name} {first name} \
             {lina@example.com} {</p>"
        );
    }

    #[test]
    fn values_are_escaped_in_html_and_kept_in_text() {
        assert_eq!(
            fill("<p>To {name}</p>", &values(), true),
            "<p>To Lina &lt;Haddad&gt; &amp; Co</p>"
        );
        assert_eq!(
            fill("Re: {name}", &values(), false),
            "Re: Lina <Haddad> & Co"
        );
        // A value never fills twice: a value that looks like a variable stays text.
        let tricky: HashMap<String, String> = [
            ("name".to_string(), "{email}".to_string()),
            ("email".to_string(), "x@example.com".to_string()),
        ]
        .into_iter()
        .collect();
        assert_eq!(fill("{name}", &tricky, false), "{email}");
    }

    #[test]
    fn placeholders_are_listed_once_in_order() {
        assert_eq!(
            placeholders("Hi {first_name}, {date} and {first_name} {Not} {a b} {} {x_1}"),
            vec!["{first_name}", "{date}", "{x_1}"]
        );
        assert!(placeholders("Nothing to fill: {, }, {}").is_empty());
    }
}
