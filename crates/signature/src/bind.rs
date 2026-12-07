//! Field binding: puts the fields into any HTML whose parts are marked with `data-hb`, so a
//! field edit works on an AI design too.
//!
//! The `data-hb` contract:
//! - `name`, `title`, `company`, `phone`: the element's content becomes the field's text.
//! - `role`: the title and the company, each kept whole, with a dot between.
//! - `links`: the links, drawn again in the signature's link style and accent.
//! - `logo`: an `img` (or the first `img` inside the element) takes the logo's address and
//!   keeps the design's height, with the width from the logo's own shape. With no logo, the
//!   image goes.
//!
//! The content of a marked element is replaced whole. HTML with no mark stays exactly as it is.

use crate::html::{self, Element, Node};
use crate::model::{Fields, Logo, Signature};
use crate::render::{self, Icons, Palette, Paper, logo_box};

/// The HTML with the signature's fields in its marked parts.
pub fn bind(html: &str, sig: &Signature, icons: &Icons) -> String {
    let mut nodes = html::parse(html);
    let mut marked = false;
    html::walk(&nodes, &mut |e| marked |= e.attr("data-hb").is_some());
    if !marked {
        return html.to_owned();
    }
    let palette = Palette::new(sig.accent.tones(), Paper::Light);
    let ctx = Ctx {
        fields: &sig.fields,
        links: html::parse(&render::links_inner(
            &sig.fields,
            sig.link_style,
            &palette,
            icons,
        )),
        role: html::parse(&render::role_inner(&sig.fields)),
    };
    bind_nodes(&mut nodes, &ctx);
    html::write(&nodes)
}

struct Ctx<'a> {
    fields: &'a Fields,
    links: Vec<Node>,
    role: Vec<Node>,
}

fn text(s: &str) -> Vec<Node> {
    let s = s.trim();
    if s.is_empty() {
        Vec::new()
    } else {
        vec![Node::Text(s.to_owned())]
    }
}

fn bind_nodes(nodes: &mut Vec<Node>, ctx: &Ctx) {
    nodes.retain_mut(|node| {
        let Node::Element(e) = node else {
            return true;
        };
        match e.attr("data-hb").unwrap_or("") {
            "name" => e.children = text(&ctx.fields.name),
            "title" => e.children = text(&ctx.fields.title),
            "company" => e.children = text(&ctx.fields.company),
            "phone" => e.children = text(&ctx.fields.phone),
            "role" => e.children = ctx.role.clone(),
            "links" => e.children = ctx.links.clone(),
            "logo" => {
                return match &ctx.fields.logo {
                    Some(logo) => {
                        set_logo(e, logo, &ctx.fields.company);
                        true
                    }
                    // An image goes; a box keeps its place, empty.
                    None if e.name == "img" => false,
                    None => {
                        e.children.clear();
                        true
                    }
                };
            }
            _ => bind_nodes(&mut e.children, ctx),
        }
        true
    });
}

fn set_logo(e: &mut Element, logo: &Logo, company: &str) {
    if e.name != "img" {
        if let Some(img) = first_img(&mut e.children) {
            set_logo(img, logo, company);
        }
        return;
    }
    let height = e
        .attr("height")
        .and_then(|h| h.trim().parse::<u32>().ok())
        .filter(|h| (1..=400).contains(h))
        .unwrap_or_else(|| logo.size.px());
    let (w, h) = logo_box(logo, height);
    e.set_attr("src", &logo.url);
    e.set_attr("width", &w.to_string());
    e.set_attr("height", &h.to_string());
    e.set_attr("alt", company.trim());
}

fn first_img(nodes: &mut [Node]) -> Option<&mut Element> {
    for node in nodes {
        if let Node::Element(e) = node {
            if e.name == "img" {
                return Some(e);
            }
            if let Some(found) = first_img(&mut e.children) {
                return Some(found);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Builtin, Design, Link, LogoSize};
    use crate::render::tests::{hosted, icons, lina};
    use crate::render::{Paper, html_text, render};

    /// The prototype's "ai-band" design, as AI would write it.
    pub(crate) fn band() -> String {
        format!(
            "<table cellpadding=\"0\" cellspacing=\"0\" role=\"presentation\" style=\"font-size:13px;line-height:19px;color:#1f1f23;border-collapse:collapse\">\
             <tr><td style=\"height:3px;background:#4f46e5;font-size:1px;line-height:1px\">&nbsp;</td></tr>\
             <tr><td style=\"padding-top:14px\"><table cellpadding=\"0\" cellspacing=\"0\" role=\"presentation\" style=\"border-collapse:collapse\"><tr>\
             <td valign=\"middle\" style=\"padding-right:12px\"><img data-hb=\"logo\" src=\"{}\" width=\"40\" height=\"40\" alt=\"Acme\" style=\"display:block;border-radius:9px\"></td>\
             <td valign=\"middle\"><div data-hb=\"name\" style=\"font-size:16px;line-height:22px;font-weight:600;color:#1f1f23\">Lina Haddad</div>\
             <div style=\"color:#5b5b66\"><span data-hb=\"title\">Head of Design</span> · <span data-hb=\"company\">Acme</span></div></td></tr></table>\
             <table cellpadding=\"0\" cellspacing=\"0\" role=\"presentation\" style=\"border-collapse:collapse\"><tr>\
             <td style=\"padding-right:16px;border-right:1px solid #e4e4e7\"><div data-hb=\"phone\" style=\"color:#5b5b66\">+1 555 0100</div></td>\
             <td style=\"padding-left:16px\"><div data-hb=\"links\">old links</div></td></tr></table></td></tr></table>",
            hosted('a')
        )
    }

    fn ai(html: String) -> crate::model::Signature {
        crate::model::Signature {
            design: Design::Ai,
            html,
            ..lina(Builtin::Side)
        }
    }

    #[test]
    fn binds_fields_into_an_ai_design() {
        let mut sig = ai(band());
        sig.fields.name = "Lina H.".into();
        sig.fields.title = "Design Lead".into();
        sig.fields.phone = String::new();
        sig.fields.links.push(Link {
            url: "github.com/lina".into(),
            label: None,
        });
        let out = render(&sig, &icons(), Paper::Light);
        assert!(out.contains("<div data-hb=\"name\" style=\"font-size:16px;line-height:22px;font-weight:600;color:#1f1f23\">Lina H.</div>"));
        assert!(out.contains("<span data-hb=\"title\">Design Lead</span>"));
        assert!(out.contains("<div data-hb=\"phone\" style=\"color:#5b5b66\"></div>"));
        assert!(!out.contains("old links"));
        // The links block is the built-in one; GitHub has no hosted icon yet, so it shows words.
        assert!(out.contains(&format!("<img src=\"{}\"", hosted('1'))));
        assert!(out.contains(">GitHub</a>"));
        // The design itself is unchanged: the band, the 40 px logo.
        assert!(out.contains("height:3px;background:#4f46e5"));
        assert!(out.contains("width=\"40\" height=\"40\""));
        assert_eq!(html_text(&out).lines().next(), Some("Lina H."));
    }

    #[test]
    fn logo_follows_the_field() {
        let mut sig = ai(band());
        sig.fields.logo = Some(Logo {
            url: hosted('c'),
            width: 300,
            height: 100,
            size: LogoSize::L,
        });
        let out = bind(&sig.html, &sig, &icons());
        assert!(out.contains(&format!(
            "<img data-hb=\"logo\" src=\"{}\" width=\"120\" height=\"40\" alt=\"Acme\"",
            hosted('c')
        )));
        sig.fields.logo = None;
        let out = bind(&sig.html, &sig, &icons());
        assert!(!out.contains("<img data-hb=\"logo\""));
        // A box around the image keeps its place.
        let boxed = format!(
            "<div data-hb=\"logo\"><a href=\"https://acme.example.com\"><img src=\"{}\" height=\"30\"></a></div>",
            hosted('a')
        );
        sig.fields.logo = Some(Logo {
            url: hosted('d'),
            width: 64,
            height: 64,
            size: LogoSize::S,
        });
        assert_eq!(
            bind(&boxed, &sig, &icons()),
            format!(
                "<div data-hb=\"logo\"><a href=\"https://acme.example.com\"><img src=\"{}\" height=\"30\" width=\"30\" alt=\"Acme\"></a></div>",
                hosted('d')
            )
        );
    }

    #[test]
    fn role_mark_and_escaping() {
        let mut sig = ai("<div data-hb=\"role\">x</div>".into());
        sig.fields.title = "R&D <lead>".into();
        assert_eq!(
            bind(&sig.html, &sig, &icons()),
            "<div data-hb=\"role\"><span style=\"white-space:nowrap\">R&amp;D &lt;lead&gt;</span>&nbsp;· <span style=\"white-space:nowrap\">Acme</span></div>"
        );
    }

    #[test]
    fn unmarked_html_stays_as_it_is() {
        let sig = lina(Builtin::Side);
        let html = "<p>Lina  <b>Haddad</b><!-- kept --></p>";
        assert_eq!(bind(html, &sig, &icons()), html);
    }

    #[test]
    fn a_builtin_render_binds_to_the_same_fields() {
        let before = lina(Builtin::Side);
        let mut after = before.clone();
        after.fields.name = "Lina Haddad-Smith".into();
        after.fields.company = "Acme Labs".into();
        after.fields.links.remove(1);
        let html = render(&before, &icons(), Paper::Light);
        let bound = bind(&html, &after, &icons());
        // The logo's `alt` follows the company too.
        assert_eq!(bound, render(&after, &icons(), Paper::Light));
    }
}
