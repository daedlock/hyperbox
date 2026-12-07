//! Inline styles: read a `style` attribute into declarations, check them, write them back.

/// One `property: value`. The property is lowercase.
#[derive(Debug, Clone, PartialEq)]
pub struct Decl {
    pub prop: String,
    pub value: String,
}

/// The declarations of a `style` attribute, in order. Semicolons inside quotes or brackets do
/// not split.
pub fn parse(style: &str) -> Vec<Decl> {
    let mut out = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, None::<char>, 0usize);
    let mut push = |part: &str| {
        if let Some((p, v)) = part.split_once(':') {
            let prop = p.trim().to_ascii_lowercase();
            let value = v.trim();
            if !prop.is_empty() && !value.is_empty() {
                out.push(Decl {
                    prop,
                    value: value.to_owned(),
                });
            }
        }
    };
    for (i, c) in style.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            (None, ';') if depth <= 0 => {
                push(&style[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    push(&style[start..]);
    out
}

pub fn write(decls: &[Decl]) -> String {
    decls
        .iter()
        .map(|d| format!("{}:{}", d.prop, d.value))
        .collect::<Vec<_>>()
        .join(";")
}

/// The properties a signature may set: text, boxes, tables. No positioning, no transforms, no
/// animations, no images.
const ALLOWED: &[&str] = &[
    "background",
    "background-color",
    "border",
    "border-bottom",
    "border-bottom-color",
    "border-bottom-style",
    "border-bottom-width",
    "border-collapse",
    "border-color",
    "border-left",
    "border-left-color",
    "border-left-style",
    "border-left-width",
    "border-radius",
    "border-right",
    "border-right-color",
    "border-right-style",
    "border-right-width",
    "border-spacing",
    "border-style",
    "border-top",
    "border-top-color",
    "border-top-style",
    "border-top-width",
    "border-width",
    "color",
    "direction",
    "display",
    "font",
    "font-family",
    "font-size",
    "font-style",
    "font-variant",
    "font-weight",
    "height",
    "letter-spacing",
    "line-height",
    "margin",
    "margin-bottom",
    "margin-left",
    "margin-right",
    "margin-top",
    "max-width",
    "min-width",
    "overflow-wrap",
    "padding",
    "padding-bottom",
    "padding-left",
    "padding-right",
    "padding-top",
    "table-layout",
    "text-align",
    "text-decoration",
    "text-transform",
    "vertical-align",
    "white-space",
    "width",
    "word-break",
];

const DISPLAY: &[&str] = &[
    "block",
    "inline",
    "inline-block",
    "none",
    "table",
    "table-cell",
    "table-row",
];

/// A declaration that may stay in a signature: an allowed property, a short value of plain
/// characters, and nothing that loads or runs anything (`url()`, `expression()`, `image-set()`,
/// escapes, `var()`, `@import`).
pub fn allowed(d: &Decl) -> bool {
    if !ALLOWED.contains(&d.prop.as_str()) || d.value.len() > 200 {
        return false;
    }
    let v = d.value.to_ascii_lowercase();
    let plain = v.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || " #%.,()'\"-+/_!".contains(c)
            || (c.is_alphabetic() && !c.is_ascii())
    });
    if !plain {
        return false;
    }
    const BAD: &[&str] = &[
        "url",
        "expression",
        "image",
        "gradient",
        "var(",
        "attr(",
        "calc(",
        "env(",
        "element(",
        "javascript",
        "/*",
    ];
    if BAD.iter().any(|b| v.contains(b)) {
        return false;
    }
    match d.prop.as_str() {
        "display" => DISPLAY.contains(&v.trim_end_matches("!important").trim()),
        // A background is a colour only.
        "background" => crate::color::parse(v.trim_end_matches("!important").trim()).is_some(),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_declarations() {
        let d = parse("color: #000; font-family: 'A;B', Arial ;; background:rgb(1,2,3)");
        assert_eq!(d.len(), 3);
        assert_eq!(d[1].value, "'A;B', Arial");
        assert_eq!(
            write(&d),
            "color:#000;font-family:'A;B', Arial;background:rgb(1,2,3)"
        );
    }

    #[test]
    fn allows_plain_style_only() {
        let ok = |s: &str| parse(s).iter().all(allowed);
        assert!(ok(
            "color:#1f1f23;font-size:13px;padding:0 0 0 14px;border-left:2px solid #4f46e5"
        ));
        assert!(ok(
            "font-family:-apple-system,'Segoe UI',Helvetica,Arial,sans-serif"
        ));
        assert!(ok("display:inline-block;vertical-align:-3px"));
        for bad in [
            "background:url(https://example.com/x.png)",
            "background:#fff url(x)",
            "background-image:url(x)",
            "width:expression(alert(1))",
            "color:\\72 ed",
            "position:fixed",
            "display:flex",
            "behavior:url(x.htc)",
            "color:var(--x)",
            "background:linear-gradient(red,blue)",
            "font-family:x</style>",
            "font-family:url(x)",
            "list-style-image:url(x)",
        ] {
            assert!(!ok(bad), "{bad}");
        }
    }
}
