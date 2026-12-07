//! A signature to mail HTML: the three built-in designs, and the AI and own designs with the
//! fields bound in. Mail-safe HTML: tables, inline styles, images only from the image host.
//!
//! The built-in designs follow the approved prototype exactly (sizes, colours, the rule as its
//! own cell). Every field is marked with `data-hb`, so a click on a line edits that field,
//! whatever the design is.

use std::collections::BTreeMap;

use crate::color::{Rgb, Tones};
use crate::html::{self, escape};
use crate::links::{self, LinkKind};
use crate::model::{Builtin, Design, Fields, LinkStyle, Logo, Signature};
use crate::{bind, dark};

/// The hosted icon PNG of each link kind, in the accent's icon tone. A kind with no icon shows
/// its words.
pub type Icons = BTreeMap<LinkKind, String>;

/// The paper the signature is drawn for. Mail always goes out as [`Paper::Light`]; the dark
/// paper is the settings' preview of what dark mail programs show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paper {
    Light,
    Dark,
}

const FONT: &str = "font-family:-apple-system,'Segoe UI',Helvetica,Arial,sans-serif;";

/// The text colours of the built-in designs.
pub(crate) struct Palette {
    pub ink: &'static str,
    pub muted: &'static str,
    pub dot: &'static str,
    pub link: Rgb,
}

impl Palette {
    pub(crate) fn new(tones: Tones, paper: Paper) -> Palette {
        match paper {
            Paper::Light => Palette {
                ink: "#1f1f23",
                muted: "#5b5b66",
                dot: "#b4b4bc",
                link: tones.link,
            },
            Paper::Dark => Palette {
                ink: "#ececf1",
                muted: "#a1a1aa",
                dot: "#52525b",
                link: tones.dark_link,
            },
        }
    }
}

/// The signature's mail HTML.
pub fn render(sig: &Signature, icons: &Icons, paper: Paper) -> String {
    let html = match sig.design {
        Design::Builtin(b) => return builtin(sig, b, icons, paper),
        Design::Ai => bind::bind(&sig.html, sig, icons),
        Design::Custom => sig.html.clone(),
    };
    match paper {
        Paper::Light => html,
        Paper::Dark => dark::darken(&html),
    }
}

fn part(name: &str, inner: &str, style: &str) -> String {
    if style.is_empty() {
        format!("<div data-hb=\"{name}\">{inner}</div>")
    } else {
        format!("<div data-hb=\"{name}\" style=\"{style}\">{inner}</div>")
    }
}

/// The title and the company, each kept whole, with a dot between.
pub(crate) fn role_inner(fields: &Fields) -> String {
    [&fields.title, &fields.company]
        .into_iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| format!("<span style=\"white-space:nowrap\">{}</span>", escape(s)))
        .collect::<Vec<_>>()
        .join("&nbsp;· ")
}

/// The links, as the link style shows them.
pub(crate) fn links_inner(
    fields: &Fields,
    style: LinkStyle,
    palette: &Palette,
    icons: &Icons,
) -> String {
    let sep = format!(" <span style=\"color:{}\">·</span> ", palette.dot);
    let items: Vec<String> = fields
        .links
        .iter()
        .filter_map(|l| {
            let href = links::href(&l.url)?;
            let kind = links::kind_of(&l.url);
            let words = l
                .label
                .as_deref()
                .map(str::trim)
                .filter(|w| !w.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| links::default_words(&l.url));
            let icon = icons.get(&kind).filter(|_| style != LinkStyle::Words);
            let img = icon.map(|src| {
                format!(
                    "<img src=\"{}\" width=\"16\" height=\"16\" alt=\"{}\" style=\"display:inline-block;vertical-align:-3px;border:0\">",
                    escape(src),
                    escape(kind.name())
                )
            });
            let inner = match (style, img) {
                (LinkStyle::Icons, Some(img)) => img,
                (LinkStyle::Both, Some(img)) => format!("{img}&nbsp;{}", escape(&words)),
                _ => escape(&words),
            };
            let block = if style == LinkStyle::Icons {
                ";display:inline-block;padding-right:10px"
            } else {
                ""
            };
            Some(format!(
                "<a href=\"{}\" style=\"color:{};text-decoration:none{block}\">{inner}</a>",
                escape(&href),
                palette.link
            ))
        })
        .collect();
    items.join(if style == LinkStyle::Icons { "" } else { &sep })
}

/// The width and height a logo shows at for a height: its own shape, at most 4 times as wide
/// as high.
pub(crate) fn logo_box(logo: &Logo, height: u32) -> (u32, u32) {
    if logo.width == 0 || logo.height == 0 {
        return (height, height);
    }
    let width = (height as f64 * logo.width as f64 / logo.height as f64).round() as u32;
    (width.clamp(1, height * 4), height)
}

fn builtin(sig: &Signature, design: Builtin, icons: &Icons, paper: Paper) -> String {
    let f = &sig.fields;
    let tones = sig.accent.tones();
    let p = Palette::new(tones, paper);
    let top = design == Builtin::Top;
    let style = sig.link_style;

    let links = links_inner(f, style, &p, icons);
    let links = if links.is_empty() {
        String::new()
    } else if style == LinkStyle::Icons {
        part(
            "links",
            &links,
            "padding-top:4px;line-height:16px;white-space:nowrap",
        )
    } else {
        part("links", &links, "")
    };
    let name = if f.name.trim().is_empty() {
        String::new()
    } else {
        let color = if top { p.link.hex() } else { p.ink.to_owned() };
        let size = if top {
            ";font-size:15px;line-height:21px"
        } else {
            ""
        };
        part(
            "name",
            &escape(f.name.trim()),
            &format!("font-weight:600;color:{color}{size}"),
        )
    };
    let role = role_inner(f);
    let role = if role.is_empty() {
        role
    } else {
        part("role", &role, &format!("color:{}", p.muted))
    };
    let phone = if f.phone.trim().is_empty() {
        String::new()
    } else {
        part(
            "phone",
            &escape(f.phone.trim()),
            &format!("color:{}", p.muted),
        )
    };
    let img = f.logo.as_ref().map(|logo| {
        let (w, h) = logo_box(logo, logo.size.px());
        let square = (w as f64 / h as f64 - 1.0).abs() <= 0.1;
        let radius = if square {
            (h as f64 * 0.22).round() as u32
        } else {
            0
        };
        let round = if radius > 0 {
            format!(";border-radius:{radius}px")
        } else {
            String::new()
        };
        format!(
            "<img data-hb=\"logo\" src=\"{}\" width=\"{w}\" height=\"{h}\" alt=\"{}\" style=\"display:block{round}\">",
            escape(&logo.url),
            escape(f.company.trim())
        )
    });
    let table = format!(
        "<table cellpadding=\"0\" cellspacing=\"0\" role=\"presentation\" style=\"{FONT}font-size:13px;line-height:19px;color:{};border-collapse:collapse\"><tr>",
        p.ink
    );
    let text = format!("{name}{role}{phone}{links}");
    match (design, img) {
        (Builtin::Top, Some(img)) => format!(
            "{table}<td><div style=\"padding-bottom:10px\">{img}</div>{name}{role}\
             <div style=\"height:8px;line-height:8px;font-size:1px\">&nbsp;</div>{phone}{links}</td></tr></table>"
        ),
        (Builtin::Side, Some(img)) => format!(
            "{table}<td valign=\"top\" style=\"padding:2px 14px 0 0\">{img}</td>\
             <td style=\"width:2px;background:{};font-size:1px;line-height:1px\">&nbsp;</td>\
             <td valign=\"top\" style=\"padding:0 0 0 14px\">{text}</td></tr></table>",
            tones.rule
        ),
        _ => format!("{table}<td>{text}</td></tr></table>"),
    }
}

/// The text of rendered HTML, for tests and the text part of an own design.
pub(crate) fn html_text(html: &str) -> String {
    html::plain_text(&html::parse(html))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::{Accent, Link, LogoSize};
    use crate::sanitize::{Policy, sanitize};

    pub(crate) fn hosted(n: char) -> String {
        format!(
            "https://r2.hyperbox.email/i/{}.png",
            n.to_string().repeat(64)
        )
    }

    pub(crate) fn lina(design: Builtin) -> Signature {
        let mut s = Signature::builtin(
            design,
            Fields {
                name: "Lina Haddad".into(),
                title: "Head of Design".into(),
                company: "Acme".into(),
                phone: "+1 555 0100".into(),
                links: vec![
                    Link {
                        url: "acme.example.com".into(),
                        label: None,
                    },
                    Link {
                        url: "linkedin.com/in/linahaddad".into(),
                        label: None,
                    },
                ],
                logo: Some(Logo {
                    url: hosted('a'),
                    width: 256,
                    height: 256,
                    size: LogoSize::M,
                }),
            },
        );
        s.accent = Accent::default();
        s
    }

    pub(crate) fn icons() -> Icons {
        [
            (LinkKind::Website, hosted('1')),
            (LinkKind::LinkedIn, hosted('2')),
        ]
        .into()
    }

    #[test]
    fn side_design_matches_the_prototype() {
        let html = render(&lina(Builtin::Side), &icons(), Paper::Light);
        let expected = format!(
            "<table cellpadding=\"0\" cellspacing=\"0\" role=\"presentation\" style=\"font-family:-apple-system,'Segoe UI',Helvetica,Arial,sans-serif;font-size:13px;line-height:19px;color:#1f1f23;border-collapse:collapse\"><tr>\
             <td valign=\"top\" style=\"padding:2px 14px 0 0\"><img data-hb=\"logo\" src=\"{}\" width=\"44\" height=\"44\" alt=\"Acme\" style=\"display:block;border-radius:10px\"></td>\
             <td style=\"width:2px;background:#4f46e5;font-size:1px;line-height:1px\">&nbsp;</td>\
             <td valign=\"top\" style=\"padding:0 0 0 14px\">\
             <div data-hb=\"name\" style=\"font-weight:600;color:#1f1f23\">Lina Haddad</div>\
             <div data-hb=\"role\" style=\"color:#5b5b66\"><span style=\"white-space:nowrap\">Head of Design</span>&nbsp;· <span style=\"white-space:nowrap\">Acme</span></div>\
             <div data-hb=\"phone\" style=\"color:#5b5b66\">+1 555 0100</div>\
             <div data-hb=\"links\" style=\"padding-top:4px;line-height:16px;white-space:nowrap\">\
             <a href=\"https://acme.example.com\" style=\"color:#4f46e5;text-decoration:none;display:inline-block;padding-right:10px\"><img src=\"{}\" width=\"16\" height=\"16\" alt=\"Website\" style=\"display:inline-block;vertical-align:-3px;border:0\"></a>\
             <a href=\"https://linkedin.com/in/linahaddad\" style=\"color:#4f46e5;text-decoration:none;display:inline-block;padding-right:10px\"><img src=\"{}\" width=\"16\" height=\"16\" alt=\"LinkedIn\" style=\"display:inline-block;vertical-align:-3px;border:0\"></a>\
             </div></td></tr></table>",
            hosted('a'),
            hosted('1'),
            hosted('2')
        );
        assert_eq!(html, expected);
    }

    #[test]
    fn top_and_plain_designs() {
        let top = render(&lina(Builtin::Top), &icons(), Paper::Light);
        assert!(top.contains("<td><div style=\"padding-bottom:10px\"><img data-hb=\"logo\""));
        assert!(top.contains(
            "<div data-hb=\"name\" style=\"font-weight:600;color:#4f46e5;font-size:15px;line-height:21px\">"
        ));
        assert!(top.contains("<div style=\"height:8px;line-height:8px;font-size:1px\">&nbsp;</div><div data-hb=\"phone\""));
        let plain = render(&lina(Builtin::Plain), &icons(), Paper::Light);
        assert!(!plain.contains("<img data-hb=\"logo\""));
        assert!(plain.contains("<tr><td><div data-hb=\"name\""));
        // Side with no logo is plain.
        let mut side = lina(Builtin::Side);
        side.fields.logo = None;
        assert_eq!(
            render(&side, &icons(), Paper::Light),
            render(&lina(Builtin::Plain), &icons(), Paper::Light)
        );
    }

    #[test]
    fn link_styles() {
        let mut s = lina(Builtin::Plain);
        s.link_style = LinkStyle::Words;
        s.fields.links[1].label = Some("Lina on LinkedIn".into());
        let html = render(&s, &icons(), Paper::Light);
        assert!(html.contains(
            "<div data-hb=\"links\"><a href=\"https://acme.example.com\" style=\"color:#4f46e5;text-decoration:none\">acme.example.com</a> <span style=\"color:#b4b4bc\">·</span> <a href=\"https://linkedin.com/in/linahaddad\" style=\"color:#4f46e5;text-decoration:none\">Lina on LinkedIn</a></div>"
        ), "{html}");
        assert!(!html.contains("<img src"));
        s.link_style = LinkStyle::Both;
        let html = render(&s, &icons(), Paper::Light);
        assert!(html.contains("alt=\"Website\" style=\"display:inline-block;vertical-align:-3px;border:0\">&nbsp;acme.example.com</a>"));
        // An icon that is not on the host yet shows the words.
        s.link_style = LinkStyle::Icons;
        let html = render(&s, &Icons::new(), Paper::Light);
        assert!(html.contains(">acme.example.com</a>"));
        // A link to another scheme is left out.
        s.fields.links.push(Link {
            url: "javascript:alert(1)".into(),
            label: None,
        });
        assert!(!render(&s, &icons(), Paper::Light).contains("javascript"));
    }

    #[test]
    fn dark_paper_uses_the_dark_tones() {
        let html = render(&lina(Builtin::Top), &icons(), Paper::Dark);
        assert!(html.contains("color:#ececf1"));
        assert!(html.contains("color:#a5b4fc"), "{html}");
        assert!(html.contains("color:#a1a1aa"));
    }

    #[test]
    fn escapes_fields() {
        let mut s = lina(Builtin::Side);
        s.fields.name = "<script>x</script> & co".into();
        s.fields.company = "\"Acme\"".into();
        let html = render(&s, &icons(), Paper::Light);
        assert!(html.contains("&lt;script&gt;x&lt;/script&gt; &amp; co"));
        assert!(html.contains("alt=\"&quot;Acme&quot;\""));
    }

    #[test]
    fn builtins_pass_the_sanitizer_unchanged() {
        for d in [Builtin::Plain, Builtin::Side, Builtin::Top] {
            for style in [LinkStyle::Icons, LinkStyle::Words, LinkStyle::Both] {
                let mut s = lina(d);
                s.link_style = style;
                s.accent = Accent::parse("#2f8f5b").unwrap();
                let html = render(&s, &icons(), Paper::Light);
                let clean = sanitize(&html, &Policy::default()).unwrap();
                assert_eq!(clean.html, html, "{d:?} {style:?}");
                assert_eq!(clean.removed, 0);
            }
        }
    }

    #[test]
    fn logo_keeps_its_shape() {
        let wide = Logo {
            url: hosted('a'),
            width: 400,
            height: 100,
            size: LogoSize::S,
        };
        assert_eq!(logo_box(&wide, 36), (144, 36));
        let very_wide = Logo {
            width: 1000,
            ..wide.clone()
        };
        assert_eq!(logo_box(&very_wide, 36), (144, 36));
        let mut s = lina(Builtin::Side);
        s.fields.logo = Some(wide);
        let html = render(&s, &icons(), Paper::Light);
        assert!(html.contains("width=\"144\" height=\"36\" alt=\"Acme\" style=\"display:block\">"));
    }

    #[test]
    fn text_of_a_render() {
        assert_eq!(
            html_text(&render(&lina(Builtin::Plain), &icons(), Paper::Light)),
            "Lina Haddad\nHead of Design · Acme\n+1 555 0100"
        );
    }
}
