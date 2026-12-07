//! The signature window's edits, history and what QML shows of them (no Qt): the model the
//! inspector reads, which parts a change touched (the mark after an AI change) and whether a
//! change moves the paper's shape or only repaints it.

use hyperbox_signature::{
    Accent, Builtin, Design, Fields, Link, LinkKind, LinkStyle, Logo, LogoSize, Preset, Signature,
    default_words, kind_of,
};
use serde_json::{Value, json};

/// The edits of one signature window.
#[derive(Debug, Clone)]
pub struct Edits {
    pub sig: Signature,
    /// The saved signature (none for a new one): Save is on when the signature differs from it.
    pub saved: Option<Signature>,
    history: Vec<Signature>,
    /// The field the last edit typed into: typing into one field is one step of Undo.
    typing: Option<String>,
    /// The last AI design, kept when the person tries a built-in one, so they can go back.
    pub ai_html: Option<String>,
    /// The design to use again after own HTML.
    pub last_design: Design,
}

impl Edits {
    pub fn new(sig: Signature, saved: Option<Signature>) -> Edits {
        let ai_html = (sig.design == Design::Ai).then(|| sig.html.clone());
        let last_design = match sig.design {
            Design::Custom => Design::Builtin(Builtin::Side),
            d => d,
        };
        Edits {
            sig,
            saved,
            history: Vec::new(),
            typing: None,
            ai_html,
            last_design,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    /// Something to save: a new signature with a name, or a change to the saved one.
    pub fn dirty(&self) -> bool {
        match &self.saved {
            None => !self.sig.fields.name.trim().is_empty() || self.sig.design == Design::Custom,
            Some(saved) => *saved != self.sig,
        }
    }

    /// Replaces the signature as one step of Undo. `typing` names the field typed into: more
    /// typing into it adds no step.
    pub fn set(&mut self, next: Signature, typing: Option<&str>) -> bool {
        if next == self.sig {
            return false;
        }
        let same_field = typing.is_some() && typing == self.typing.as_deref();
        if !same_field {
            self.history.push(self.sig.clone());
        }
        self.typing = typing.map(str::to_owned);
        if next.design == Design::Ai {
            self.ai_html = Some(next.html.clone());
        }
        if next.design != Design::Custom {
            self.last_design = next.design;
        }
        self.sig = next;
        true
    }

    /// Back one step; the signature it left, or none.
    pub fn undo(&mut self) -> Option<Signature> {
        let previous = self.history.pop()?;
        self.typing = None;
        Some(std::mem::replace(&mut self.sig, previous))
    }

    /// A copy of the signature with `edit` applied.
    pub fn with(&self, edit: impl FnOnce(&mut Signature)) -> Signature {
        let mut next = self.sig.clone();
        edit(&mut next);
        next
    }

    /// The design `id` ("plain", "side", "top", "ai"): the AI design comes back with its HTML.
    pub fn design(&self, id: &str) -> Option<Signature> {
        let design = match id {
            "plain" => Design::Builtin(Builtin::Plain),
            "side" => Design::Builtin(Builtin::Side),
            "top" => Design::Builtin(Builtin::Top),
            "ai" => Design::Ai,
            _ => return None,
        };
        let html = match design {
            Design::Ai => self.ai_html.clone()?,
            _ => String::new(),
        };
        Some(self.with(|s| {
            s.design = design;
            s.html = html;
        }))
    }

    /// The last design again, after own HTML.
    pub fn design_again(&self) -> Signature {
        let design = self.last_design;
        let html = match design {
            Design::Ai => self.ai_html.clone().unwrap_or_default(),
            _ => String::new(),
        };
        let design = if design == Design::Ai && html.is_empty() {
            Design::Builtin(Builtin::Side)
        } else {
            design
        };
        self.with(|s| {
            s.design = design;
            s.html = html;
        })
    }
}

/// Sets the field `key` (name, title, company, phone).
pub fn set_field(sig: &mut Signature, key: &str, value: &str) {
    let f = &mut sig.fields;
    let slot = match key {
        "name" => &mut f.name,
        "title" => &mut f.title,
        "company" => &mut f.company,
        "phone" => &mut f.phone,
        _ => return,
    };
    *slot = value.to_owned();
}

/// `#rrggbb` or a preset id.
pub fn accent_id(a: Accent) -> String {
    a.into()
}

pub fn design_id(d: Design) -> String {
    d.into()
}

fn style_id(s: LinkStyle) -> &'static str {
    match s {
        LinkStyle::Icons => "icons",
        LinkStyle::Words => "words",
        LinkStyle::Both => "both",
    }
}

pub fn parse_style(s: &str) -> Option<LinkStyle> {
    Some(match s {
        "icons" => LinkStyle::Icons,
        "words" => LinkStyle::Words,
        "both" => LinkStyle::Both,
        _ => return None,
    })
}

fn size_id(s: LogoSize) -> &'static str {
    match s {
        LogoSize::S => "s",
        LogoSize::M => "m",
        LogoSize::L => "l",
    }
}

pub fn parse_size(s: &str) -> Option<LogoSize> {
    Some(match s {
        "s" => LogoSize::S,
        "m" => LogoSize::M,
        "l" => LogoSize::L,
        _ => return None,
    })
}

/// The type a link field names: "Website", "Booking link", the site's name, or "Link" before
/// an address is pasted.
pub fn link_type(url: &str) -> &'static str {
    if url.trim().is_empty() {
        return "Link";
    }
    match kind_of(url) {
        LinkKind::Booking => "Booking link",
        k => k.name(),
    }
}

/// What the inspector shows: the design, the colour, the fields and the links.
pub fn model(edits: &Edits) -> Value {
    let s = &edits.sig;
    let f = &s.fields;
    let links: Vec<Value> = f
        .links
        .iter()
        .map(|l| {
            let kind = if l.url.trim().is_empty() {
                LinkKind::Other
            } else {
                kind_of(&l.url)
            };
            json!({
                "url": l.url,
                "kind": kind.id(),
                "type": link_type(&l.url),
                "words": l.label.clone().unwrap_or_else(|| default_words(&l.url)),
            })
        })
        .collect();
    let presets: Vec<Value> = Preset::ALL
        .iter()
        .map(|p| json!({ "id": p.id(), "color": p.color().hex() }))
        .collect();
    json!({
        "design": design_id(s.design),
        "hasAi": edits.ai_html.is_some(),
        "accent": accent_id(s.accent),
        "presets": presets,
        "linkStyle": style_id(s.link_style),
        "logoSize": size_id(f.logo.as_ref().map_or(LogoSize::M, |l| l.size)),
        "name": f.name,
        "title": f.title,
        "company": f.company,
        "phone": f.phone,
        "links": links,
        "logo": f.logo.as_ref().map(|l| json!({ "url": l.url, "width": l.width, "height": l.height })),
    })
}

/// The parts that differ between two signatures, as the paper's marks name them: the mark
/// after an AI change shows on each.
pub fn changed(a: &Signature, b: &Signature) -> Vec<&'static str> {
    let (fa, fb) = (&a.fields, &b.fields);
    let mut out = Vec::new();
    let accent = a.accent != b.accent;
    let shape = a.design != b.design || a.html != b.html;
    if fa.name != fb.name || shape || accent {
        out.push("name");
    }
    if fa.title != fb.title || fa.company != fb.company || shape {
        out.extend(["role", "title", "company"]);
    }
    if fa.phone != fb.phone || shape {
        out.push("phone");
    }
    if fa.links != fb.links || a.link_style != b.link_style || accent || shape {
        out.push("links");
    }
    if fa.logo != fb.logo || accent || shape {
        out.push("logo");
    }
    out
}

/// A change of shape (the design, the sizes, which parts show) rises as it comes in; a change
/// of paint (colour, words) fades in place.
pub fn is_shape(a: &Signature, b: &Signature) -> bool {
    let (fa, fb) = (&a.fields, &b.fields);
    let parts = |f: &Fields| {
        (
            f.title.is_empty() && f.company.is_empty(),
            f.phone.is_empty(),
            f.links.len(),
            f.logo.as_ref().map(|l| l.size),
        )
    };
    a.design != b.design
        || a.html != b.html
        || a.link_style != b.link_style
        || parts(fa) != parts(fb)
}

/// The company a work address suggests ("lina@acme.example.com" → "Acme"); none for a public
/// mail service.
pub fn company_from(address: &str) -> String {
    const PUBLIC: &[&str] = &[
        "gmail",
        "googlemail",
        "outlook",
        "hotmail",
        "live",
        "msn",
        "yahoo",
        "icloud",
        "me",
        "mac",
        "proton",
        "protonmail",
        "pm",
        "aol",
        "gmx",
        "mail",
        "yandex",
        "zoho",
        "fastmail",
        "hey",
        "tutanota",
        "tuta",
        "example",
    ];
    let Some(domain) = address
        .rsplit_once('@')
        .map(|(_, d)| d.trim().to_lowercase())
    else {
        return String::new();
    };
    let first = domain.split('.').next().unwrap_or_default();
    if first.is_empty()
        || PUBLIC.contains(&first)
        || !first.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return String::new();
    }
    let mut chars = first.chars();
    chars
        .next()
        .map(|c| c.to_ascii_uppercase().to_string() + chars.as_str())
        .unwrap_or_default()
}

/// A new signature from what Hyperbox knows before it looks in sent mail.
pub fn start(name: &str, address: &str) -> Signature {
    Signature::builtin(
        Builtin::Plain,
        Fields {
            name: name.trim().to_owned(),
            company: company_from(address),
            ..Fields::default()
        },
    )
}

/// The start signature with what sent mail gave: the found fields where the start has none.
pub fn with_found(start: &Signature, found: &Fields) -> Signature {
    let mut next = start.clone();
    let f = &mut next.fields;
    let take = |own: &mut String, found: &str| {
        if !found.trim().is_empty() {
            *own = found.trim().to_owned();
        }
    };
    take(&mut f.name, &found.name);
    take(&mut f.title, &found.title);
    take(&mut f.company, &found.company);
    take(&mut f.phone, &found.phone);
    if !found.links.is_empty() {
        f.links = found.links.clone();
    }
    next
}

/// The start signature with what the company's website gave: its name where the start has
/// none or only the one made from the domain, and its logo (with the logo beside the text).
pub fn with_site(sig: &mut Signature, address: &str, company: Option<&str>, logo: Option<Logo>) {
    let f = &mut sig.fields;
    if let Some(company) = company.map(str::trim).filter(|c| !c.is_empty())
        && (f.company.is_empty() || f.company == company_from(address))
    {
        f.company = company.to_owned();
    }
    if f.logo.is_none()
        && let Some(logo) = logo
    {
        f.logo = Some(logo);
        if sig.design == Design::Builtin(Builtin::Plain) {
            sig.design = Design::Builtin(Builtin::Side);
        }
    }
}

/// A new empty link at the end.
pub fn add_link(sig: &mut Signature) {
    sig.fields.links.push(Link {
        url: String::new(),
        label: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sig() -> Signature {
        let mut s = start("Lina Haddad", "lina@acme.example.com");
        s.fields.title = "Head of Design".into();
        s
    }

    #[test]
    fn typing_into_one_field_is_one_undo_step() {
        let mut e = Edits::new(sig(), Some(sig()));
        assert!(!e.dirty());
        for name in ["L", "Li", "Lin"] {
            let next = e.with(|s| set_field(s, "name", name));
            e.set(next, Some("name"));
        }
        let next = e.with(|s| set_field(s, "phone", "+1 555"));
        e.set(next, Some("phone"));
        assert!(e.dirty());
        e.undo();
        assert_eq!(e.sig.fields.name, "Lin");
        e.undo();
        assert_eq!(e.sig.fields.name, "Lina Haddad");
        assert!(!e.can_undo() && !e.dirty());
    }

    #[test]
    fn the_ai_design_stays_after_a_built_in_one() {
        let mut ai = sig();
        ai.design = Design::Ai;
        ai.html = "<div data-hb=\"name\">Lina</div>".into();
        let mut e = Edits::new(sig(), None);
        assert!(e.design("ai").is_none(), "no AI design yet");
        e.set(ai.clone(), None);
        let side = e.design("side").unwrap();
        e.set(side, None);
        assert_eq!(model(&e)["hasAi"], true);
        let back = e.design("ai").unwrap();
        assert_eq!(back.html, ai.html);
    }

    #[test]
    fn own_html_goes_back_to_the_last_design() {
        let mut e = Edits::new(sig(), None);
        let top = e.design("top").unwrap();
        e.set(top, None);
        let custom = e.with(|s| {
            s.design = Design::Custom;
            s.html = "<b>Lina</b>".into();
        });
        e.set(custom, None);
        assert_eq!(e.design_again().design, Design::Builtin(Builtin::Top));
    }

    #[test]
    fn changed_parts_and_shape() {
        let a = sig();
        let mut b = a.clone();
        b.accent = Accent::Preset(Preset::Teal);
        assert_eq!(changed(&a, &b), vec!["name", "links", "logo"]);
        assert!(!is_shape(&a, &b), "a colour repaints");
        b.fields.phone = "+1 555 0142".into();
        assert!(is_shape(&a, &b), "a new line moves the paper");
        assert!(changed(&a, &b).contains(&"phone"));
    }

    #[test]
    fn the_company_comes_from_a_work_address_only() {
        assert_eq!(company_from("lina@acme.example.com"), "Acme");
        assert_eq!(company_from("lina@gmail.com"), "");
        assert_eq!(company_from("lina@example.com"), "");
        assert_eq!(company_from("nobody"), "");
    }

    #[test]
    fn the_website_fills_the_start_only() {
        let logo = Logo {
            url: "https://r2.hyperbox.email/i/a.png".into(),
            width: 180,
            height: 180,
            size: LogoSize::M,
        };
        // The company from the domain gives way to the site's name; the logo moves it beside.
        let mut sig = start("Lina Haddad", "lina@acme.example.com");
        with_site(
            &mut sig,
            "lina@acme.example.com",
            Some("Acme Labs"),
            Some(logo.clone()),
        );
        assert_eq!(sig.fields.company, "Acme Labs");
        assert_eq!(sig.fields.logo, Some(logo.clone()));
        assert_eq!(sig.design, Design::Builtin(Builtin::Side));
        // A company from sent mail stays.
        let mut sig = start("Lina Haddad", "lina@acme.example.com");
        sig.fields.company = "Acme Inc.".into();
        with_site(&mut sig, "lina@acme.example.com", Some("Acme Labs"), None);
        assert_eq!(sig.fields.company, "Acme Inc.");
        assert_eq!(sig.design, Design::Builtin(Builtin::Plain));
        // Nothing found: only the name.
        let mut sig = start("Sam Rivera", "sam@gmail.com");
        with_site(&mut sig, "sam@gmail.com", None, None);
        assert_eq!(
            sig.fields,
            Fields {
                name: "Sam Rivera".into(),
                ..Fields::default()
            }
        );
    }

    #[test]
    fn found_fields_fill_the_start() {
        let found = Fields {
            name: "Lina Haddad".into(),
            phone: "+1 555 0142".into(),
            links: vec![Link {
                url: "https://acme.example.com".into(),
                label: None,
            }],
            ..Fields::default()
        };
        let s = with_found(&start("", "lina@acme.example.com"), &found);
        assert_eq!(s.fields.name, "Lina Haddad");
        assert_eq!(s.fields.company, "Acme");
        assert_eq!(s.fields.links.len(), 1);
    }

    #[test]
    fn link_types() {
        assert_eq!(link_type(""), "Link");
        assert_eq!(link_type("linkedin.com/in/lina"), "LinkedIn");
        assert_eq!(link_type("acme.example.com"), "Website");
        assert_eq!(link_type("hyperbox.email/b/lina"), "Booking link");
    }
}
