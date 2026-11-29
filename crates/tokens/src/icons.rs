//! The icon set: the `ICONS` table of the Hyperbox UI bundle (`the Hyperbox UI bundle.js`),
//! written to `Icons.qml` so the QML Icon draws the same Lucide paths; and its `BRANDS` table, the
//! filled marks of the sign-in buttons (Google's G in its own colors, Microsoft's squares in the
//! text color).

use std::fmt::Write;

use crate::Error;

/// One icon: its name and its SVG path data, one string per `<path>`.
#[derive(Debug, PartialEq)]
pub struct Icon {
    pub name: String,
    pub paths: Vec<String>,
}

/// A brand mark: filled parts, each a color and its path data, on a 48 × 48 grid.
#[derive(Debug, PartialEq)]
pub struct Brand {
    pub name: String,
    /// (color `#rrggbb`, or `None` for the text color; path data)
    pub parts: Vec<(Option<String>, String)>,
}

/// Reads `var BRANDS = { name: [['#rrggbb', 'd'], [null, 'd'], …], … };`: a mark starts on a line
/// with `name: [[`, and its parts are the color and path pairs up to the next mark. A `null` color
/// is the text color (`currentColor` in the bundle).
pub fn parse_brands(bundle_js: &str) -> Result<Vec<Brand>, Error> {
    let start = bundle_js
        .find("var BRANDS = {")
        .ok_or_else(|| Error::new("icons.js: no `var BRANDS = {`"))?;
    let body = &bundle_js[start..];
    let end = body
        .find("};")
        .ok_or_else(|| Error::new("icons.js: BRANDS has no end"))?;
    let mut brands: Vec<(String, Vec<Option<String>>)> = Vec::new();
    for line in body[..end].lines().skip(1) {
        let line = line.trim();
        match line.split_once(": [[") {
            Some((name, rest)) => brands.push((name.trim().to_string(), values(rest))),
            None => match brands.last_mut() {
                Some((_, strings)) => strings.extend(values(line)),
                None if line.is_empty() => {}
                None => {
                    return Err(Error::new(format!(
                        "icons.js: cannot read brand line {line:?}"
                    )));
                }
            },
        }
    }
    brands
        .into_iter()
        .map(|(name, strings)| {
            let bad = || {
                Error::new(format!(
                    "icons.js: brand {name} is not color and path pairs"
                ))
            };
            if strings.is_empty() || strings.len() % 2 != 0 {
                return Err(bad());
            }
            let color_ok = |c: &Option<String>| {
                c.as_deref().is_none_or(|c| {
                    c.len() == 7
                        && c.starts_with('#')
                        && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
                })
            };
            strings
                .chunks(2)
                .map(|pair| match pair {
                    [color, Some(path)] if color_ok(color) => Ok((color.clone(), path.clone())),
                    _ => Err(bad()),
                })
                .collect::<Result<_, _>>()
                .map(|parts| Brand { name, parts })
        })
        .collect()
}

/// The values of one `BRANDS` line, in order: each quoted string, and `None` for each `null`.
fn values(line: &str) -> Vec<Option<String>> {
    let mut out = Vec::new();
    let mut rest = line;
    loop {
        let quote = rest.find('\'');
        let null = rest.find("null");
        match (quote, null) {
            (Some(q), n) if n.is_none_or(|n| q < n) => {
                let Some(len) = rest[q + 1..].find('\'') else {
                    return out;
                };
                out.push(Some(rest[q + 1..q + 1 + len].to_string()));
                rest = &rest[q + len + 2..];
            }
            (_, Some(n)) => {
                out.push(None);
                rest = &rest[n + 4..];
            }
            _ => return out,
        }
    }
}

/// Reads `var ICONS = { name: ['d', …], 'two-words': ['d'], … };`. One icon per line, paths in
/// single quotes without escapes, as the bundle writes them.
pub fn parse(bundle_js: &str) -> Result<Vec<Icon>, Error> {
    let start = bundle_js
        .find("var ICONS = {")
        .ok_or_else(|| Error::new("icons.js: no `var ICONS = {`"))?;
    let body = &bundle_js[start..];
    let end = body
        .find("};")
        .ok_or_else(|| Error::new("icons.js: ICONS has no end"))?;
    body[..end]
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let bad = || Error::new(format!("icons.js: cannot read icon line {line:?}"));
            let (name, rest) = line.split_once(':').ok_or_else(bad)?;
            let list = rest
                .trim()
                .trim_end_matches(',')
                .strip_prefix('[')
                .and_then(|r| r.strip_suffix(']'))
                .ok_or_else(bad)?;
            let paths: Vec<String> = list
                .split('\'')
                .skip(1)
                .step_by(2)
                .map(str::to_string)
                .collect();
            if paths.is_empty() {
                return Err(bad());
            }
            Ok(Icon {
                name: name.trim().trim_matches('\'').to_string(),
                paths,
            })
        })
        .collect()
}

/// One `<path>`'s data, safe to join with others. SVG reads a path's leading `m` as an absolute
/// move, and the pairs after it as relative line-tos; in a joined string that `m` would be relative
/// to the end of the previous path. So `m9 13 3 3` becomes `M9 13 l3 3`.
fn standalone(path: &str) -> String {
    let Some(rest) = path.strip_prefix('m') else {
        return path.to_string();
    };
    let pair_end = number_end(rest, 0).and_then(|i| number_end(rest, i));
    match pair_end {
        Some(end) => {
            let (pair, tail) = rest.split_at(end);
            let tail_starts_with_number = tail
                .trim_start()
                .starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'));
            if tail_starts_with_number {
                format!("M{pair} l{}", tail.trim_start())
            } else {
                format!("M{pair}{tail}")
            }
        }
        None => format!("M{rest}"),
    }
}

/// The end of the SVG number that starts at or after `from` (skipping separators), if any.
fn number_end(s: &str, from: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = from;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b',') {
        i += 1;
    }
    let start = i;
    if i < bytes.len() && (bytes[i] == b'-' || bytes[i] == b'+') {
        i += 1;
    }
    let mut dot = false;
    while i < bytes.len() && (bytes[i].is_ascii_digit() || (bytes[i] == b'.' && !dot)) {
        dot |= bytes[i] == b'.';
        i += 1;
    }
    (i > start && bytes[start..i].iter().any(u8::is_ascii_digit)).then_some(i)
}

/// `Icons.qml`: a singleton that maps each icon name to its path data, all `<path>`s in one string,
/// and each brand mark to its filled parts.
pub fn icons_qml(icons: &[Icon], brands: &[Brand]) -> String {
    let mut q = String::from(
        "// Generated by hyperbox-gen-theme from crates/tokens/data/icons.js (ICONS, BRANDS). Do not edit.\n",
    );
    q.push_str("pragma Singleton\nimport QtQuick\n\nQtObject {\n    // Lucide geometry on a 24 × 24 grid.\n    readonly property var paths: ({\n");
    for icon in icons {
        let joined: Vec<String> = icon.paths.iter().map(|p| standalone(p)).collect();
        let _ = writeln!(q, "        {:?}: {:?},", icon.name, joined.join(" "));
    }
    q.push_str("    })\n");
    q.push_str("    // Brand marks on a 48 × 48 grid, filled in the brand's own colors, never themed; a null color\n    // is the text color (the icon's color).\n    readonly property var brands: ({\n");
    for brand in brands {
        let parts: Vec<String> = brand
            .parts
            .iter()
            .map(|(color, path)| {
                let color = color.as_ref().map_or("null".into(), |c| format!("{c:?}"));
                format!("{{ \"color\": {color}, \"path\": {path:?} }}")
            })
            .collect();
        let _ = writeln!(q, "        {:?}: [{}],", brand.name, parts.join(", "));
    }
    q.push_str("    })\n}\n");
    q
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUNDLE: &str = "  var ICONS = {\n    inbox: ['M22 12h-6', 'M5 5z'],\n    'chevron-down': ['m6 9 6 6 6-6'],\n  };\n";
    const BRANDS: &str = "  var BRANDS = {\n    google: [['#4285F4', 'M46 24z'],\n      ['#34A853', 'M24 48z']]\n  };\n";

    #[test]
    fn reads_the_table() {
        let icons = parse(BUNDLE).unwrap();
        assert_eq!(
            icons[0],
            Icon {
                name: "inbox".into(),
                paths: vec!["M22 12h-6".into(), "M5 5z".into()]
            }
        );
        assert_eq!(icons[1].name, "chevron-down");
    }

    #[test]
    fn joins_paths_per_icon() {
        let q = icons_qml(&parse(BUNDLE).unwrap(), &[]);
        assert!(q.contains("\"inbox\": \"M22 12h-6 M5 5z\","));
    }

    #[test]
    fn reads_brand_marks_over_several_lines() {
        let brands = parse_brands(BRANDS).unwrap();
        assert_eq!(
            brands,
            vec![Brand {
                name: "google".into(),
                parts: vec![
                    (Some("#4285F4".into()), "M46 24z".into()),
                    (Some("#34A853".into()), "M24 48z".into())
                ],
            }]
        );
        let q = icons_qml(&[], &brands);
        assert!(q.contains(
            "\"google\": [{ \"color\": \"#4285F4\", \"path\": \"M46 24z\" }, { \"color\": \"#34A853\", \"path\": \"M24 48z\" }],"
        ));
    }

    #[test]
    fn a_null_color_is_the_text_color() {
        let brands = parse_brands(
            "  var BRANDS = {\n    microsoft: [[null, 'M1 1z'], [null, 'M2 2z']],\n    google: [['#4285F4', 'M46 24z']]\n  };\n",
        )
        .unwrap();
        assert_eq!(
            brands[0],
            Brand {
                name: "microsoft".into(),
                parts: vec![(None, "M1 1z".into()), (None, "M2 2z".into())],
            }
        );
        assert_eq!(
            brands[1].parts,
            [(Some("#4285F4".into()), "M46 24z".into())]
        );
        let q = icons_qml(&[], &brands);
        assert!(q.contains(
            "\"microsoft\": [{ \"color\": null, \"path\": \"M1 1z\" }, { \"color\": null, \"path\": \"M2 2z\" }],"
        ));
    }

    #[test]
    fn rejects_broken_brands() {
        assert!(parse_brands("no brands").is_err());
        assert!(parse_brands("var BRANDS = {\n  g: [['#4285F4']]\n};").is_err());
        assert!(parse_brands("var BRANDS = {\n  g: [['blue', 'M0 0z']]\n};").is_err());
        assert!(parse_brands("var BRANDS = {\n  g: [[null, null]]\n};").is_err());
        assert!(parse_brands("var BRANDS = {\n  g: [['M0 0z', null]]\n};").is_err());
    }

    #[test]
    fn a_leading_relative_move_becomes_absolute() {
        assert_eq!(standalone("m9 13 3 3 3-3"), "M9 13 l3 3 3-3");
        assert_eq!(standalone("m6 9 6 6 6-6"), "M6 9 l6 6 6-6");
        assert_eq!(standalone("m21 21-4.3-4.3"), "M21 21 l-4.3-4.3");
        assert_eq!(standalone("m22 2-7 20-4-9-9-4Z"), "M22 2 l-7 20-4-9-9-4Z");
        assert_eq!(standalone("m2 2h4"), "M2 2h4");
        assert_eq!(standalone("M2 2h4"), "M2 2h4");
    }

    #[test]
    fn rejects_a_broken_table() {
        assert!(parse("var ICONS = {\n  x: 'M0 0',\n};").is_err());
        assert!(parse("no icons here").is_err());
    }
}
