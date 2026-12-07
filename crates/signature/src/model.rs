//! The signature model, its stored form and the migration from the first stored form.
//!
//! An Account keeps one signature per address in `settings["signatures"]`, by lowercase
//! address. The first form was `{ html, forNew, forReplies, aboveQuote }` (the composer's
//! editor HTML). This form adds `"v": 2`, the design, the fields, the accent and the link
//! style.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::color::{self, Preset, Rgb, Tones};
use crate::sent;

/// The stored form's version.
pub const VERSION: u64 = 2;

/// One address's signature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Signature {
    pub design: Design,
    /// The mail HTML of an [`Design::Ai`] or [`Design::Custom`] design; empty for a built-in
    /// one, which is made from the fields.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub html: String,
    #[serde(default)]
    pub fields: Fields,
    #[serde(default)]
    pub accent: Accent,
    #[serde(default)]
    pub link_style: LinkStyle,
    /// Replies and forwards get it too. New mail always does.
    #[serde(default = "yes")]
    pub for_replies: bool,
    /// In a reply or a forward: above the quoted mail (else below it).
    #[serde(default = "yes")]
    pub above_quote: bool,
    /// The first form's switch for new mail. The settings have no such switch now (new mail
    /// always gets the signature); a migrated signature that had it off keeps it off, so the
    /// migration changes nothing that is sent.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub for_new: bool,
}

fn yes() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

/// The design of a signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Design {
    /// One of Hyperbox's designs, made from the fields.
    Builtin(Builtin),
    /// HTML that AI wrote, with its fields marked (`data-hb`): field edits still work.
    Ai,
    /// The person's own HTML: Hyperbox keeps it as it is.
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Builtin {
    /// Name, role, phone and links in one column; no logo.
    Plain,
    /// The logo on the left, a rule in the accent, the text on the right.
    Side,
    /// The logo above the text.
    Top,
}

impl Builtin {
    pub fn id(self) -> &'static str {
        match self {
            Builtin::Plain => "plain",
            Builtin::Side => "side",
            Builtin::Top => "top",
        }
    }
}

impl From<Design> for String {
    fn from(d: Design) -> String {
        match d {
            Design::Builtin(b) => b.id().into(),
            Design::Ai => "ai".into(),
            Design::Custom => "custom".into(),
        }
    }
}

impl TryFrom<String> for Design {
    type Error = String;

    fn try_from(s: String) -> Result<Design, String> {
        Ok(match s.as_str() {
            "plain" => Design::Builtin(Builtin::Plain),
            "side" => Design::Builtin(Builtin::Side),
            "top" => Design::Builtin(Builtin::Top),
            "ai" => Design::Ai,
            "custom" => Design::Custom,
            _ => return Err("unknown design".into()),
        })
    }
}

/// What the signature says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fields {
    pub name: String,
    pub title: String,
    pub company: String,
    pub phone: String,
    pub links: Vec<Link>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logo: Option<Logo>,
}

/// A link: the address as the person wrote it, and the words it shows (when the person
/// changed them).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// A logo on the image host: its address, its pixel size and the size it shows at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Logo {
    pub url: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub size: LogoSize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogoSize {
    S,
    #[default]
    M,
    L,
}

impl LogoSize {
    /// The height it shows at, in CSS px.
    pub fn px(self) -> u32 {
        match self {
            LogoSize::S => 36,
            LogoSize::M => 44,
            LogoSize::L => 56,
        }
    }
}

/// How links show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkStyle {
    #[default]
    Icons,
    Words,
    Both,
}

/// The accent: a preset or a colour the person picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Accent {
    Preset(Preset),
    Custom(Rgb),
}

impl Default for Accent {
    fn default() -> Accent {
        Accent::Preset(Preset::Indigo)
    }
}

impl Accent {
    /// A preset id or `#rrggbb`.
    pub fn parse(s: &str) -> Option<Accent> {
        let s = s.trim();
        if let Some(p) = Preset::from_id(&s.to_ascii_lowercase()) {
            return Some(Accent::Preset(p));
        }
        let hex = s.strip_prefix('#')?;
        (hex.len() == 6)
            .then(|| Rgb::from_hex(s))
            .flatten()
            .map(Accent::Custom)
    }

    pub fn tones(self) -> Tones {
        match self {
            Accent::Preset(p) => color::preset_tones(p),
            Accent::Custom(c) => color::custom_tones(c),
        }
    }
}

impl From<Accent> for String {
    fn from(a: Accent) -> String {
        match a {
            Accent::Preset(p) => p.id().into(),
            Accent::Custom(c) => c.hex(),
        }
    }
}

impl TryFrom<String> for Accent {
    type Error = String;

    fn try_from(s: String) -> Result<Accent, String> {
        Accent::parse(&s).ok_or_else(|| "unknown accent".into())
    }
}

/// Why a stored signature cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredError {
    /// A newer Hyperbox wrote it. Keep it as it is.
    Newer,
    /// It is not a signature.
    Invalid,
}

impl Signature {
    /// A built-in design with these fields and the default accent, links and switches.
    pub fn builtin(design: Builtin, fields: Fields) -> Signature {
        Signature {
            design: Design::Builtin(design),
            html: String::new(),
            fields,
            accent: Accent::default(),
            link_style: LinkStyle::default(),
            for_replies: true,
            above_quote: true,
            for_new: true,
        }
    }

    /// Reads a stored signature, of either form. The first form becomes [`Design::Custom`]
    /// with its HTML unchanged and its switches kept; its fields are guessed from its text where
    /// that is safe (they fill a later design or an AI suggestion, and never change this one).
    pub fn from_stored(value: &Value) -> Result<Signature, StoredError> {
        let object = value.as_object().ok_or(StoredError::Invalid)?;
        match object.get("v") {
            None => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct First {
                    html: String,
                    #[serde(default = "yes")]
                    for_new: bool,
                    #[serde(default = "yes")]
                    for_replies: bool,
                    #[serde(default = "yes")]
                    above_quote: bool,
                }
                let first: First =
                    serde_json::from_value(value.clone()).map_err(|_| StoredError::Invalid)?;
                let nodes = crate::html::parse(&first.html);
                let mut fields = sent::guess_fields(&crate::html::plain_text(&nodes));
                let mut hrefs: Vec<Link> = Vec::new();
                crate::html::walk(&nodes, &mut |e| {
                    let Some(href) = e.attr("href").filter(|_| e.name == "a").map(str::trim) else {
                        return;
                    };
                    let lower = href.to_ascii_lowercase();
                    if (lower.starts_with("https://") || lower.starts_with("http://"))
                        && !hrefs.iter().any(|l| l.url == href)
                    {
                        hrefs.push(Link {
                            url: href.to_owned(),
                            label: None,
                        });
                    }
                });
                if !hrefs.is_empty() {
                    fields.links = hrefs;
                }
                Ok(Signature {
                    design: Design::Custom,
                    fields,
                    html: first.html,
                    accent: Accent::default(),
                    link_style: LinkStyle::default(),
                    for_replies: first.for_replies,
                    above_quote: first.above_quote,
                    for_new: first.for_new,
                })
            }
            Some(v) if v.as_u64() == Some(VERSION) => {
                serde_json::from_value(value.clone()).map_err(|_| StoredError::Invalid)
            }
            Some(v) if v.as_u64().is_some_and(|v| v > VERSION) => Err(StoredError::Newer),
            Some(_) => Err(StoredError::Invalid),
        }
    }

    /// The stored form.
    pub fn to_stored(&self) -> Value {
        let mut value = serde_json::to_value(self).unwrap_or(Value::Null);
        if let Some(object) = value.as_object_mut() {
            object.insert("v".into(), VERSION.into());
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Signature {
        Signature {
            design: Design::Builtin(Builtin::Side),
            html: String::new(),
            fields: Fields {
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
                        url: "linkedin.com/in/lina".into(),
                        label: Some("Lina on LinkedIn".into()),
                    },
                ],
                logo: Some(Logo {
                    url: format!("https://r2.hyperbox.email/i/{}.png", "a".repeat(64)),
                    width: 256,
                    height: 256,
                    size: LogoSize::L,
                }),
            },
            accent: Accent::Custom(Rgb::new(0x2f, 0x8f, 0x5b)),
            link_style: LinkStyle::Both,
            for_replies: false,
            above_quote: true,
            for_new: true,
        }
    }

    #[test]
    fn stored_form_round_trips() {
        let s = sample();
        let stored = s.to_stored();
        assert_eq!(stored["v"], 2);
        assert_eq!(stored["design"], "side");
        assert_eq!(stored["accent"], "#2f8f5b");
        assert_eq!(stored["linkStyle"], "both");
        assert!(stored.get("forNew").is_none());
        assert_eq!(Signature::from_stored(&stored).unwrap(), s);
        let preset = Signature {
            accent: Accent::Preset(Preset::Teal),
            design: Design::Ai,
            html: "<div data-hb=\"name\">Lina</div>".into(),
            ..s
        };
        assert_eq!(Signature::from_stored(&preset.to_stored()).unwrap(), preset);
    }

    #[test]
    fn migrates_the_first_form_without_loss() {
        let html = "<p><b>Lina Haddad</b></p><p>Head of Design · Acme</p><p>+1 555 0100</p>\
                    <p><a href=\"https://acme.example.com\">acme.example.com</a></p>";
        let first = json!({"html": html, "forNew": false, "forReplies": true, "aboveQuote": false});
        let s = Signature::from_stored(&first).unwrap();
        assert_eq!(s.design, Design::Custom);
        assert_eq!(s.html, html);
        assert!(!s.for_new);
        assert!(s.for_replies);
        assert!(!s.above_quote);
        assert_eq!(s.fields.name, "Lina Haddad");
        assert_eq!(s.fields.title, "Head of Design");
        assert_eq!(s.fields.company, "Acme");
        assert_eq!(s.fields.phone, "+1 555 0100");
        assert_eq!(s.fields.links[0].url, "https://acme.example.com");
        // The off switch survives a save in the new form.
        let again = Signature::from_stored(&s.to_stored()).unwrap();
        assert_eq!(again, s);
        assert_eq!(s.to_stored()["forNew"], false);
        // Switches the first form left out are on.
        let bare = Signature::from_stored(&json!({"html": "<p>Lina</p>"})).unwrap();
        assert!(bare.for_new && bare.for_replies && bare.above_quote);
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        assert_eq!(
            Signature::from_stored(&json!({"v": 3, "design": "hologram"})),
            Err(StoredError::Newer)
        );
        assert_eq!(
            Signature::from_stored(&json!("x")),
            Err(StoredError::Invalid)
        );
        assert_eq!(
            Signature::from_stored(&json!({"v": 2, "design": "nope"})),
            Err(StoredError::Invalid)
        );
        assert_eq!(
            Signature::from_stored(&json!({"v": 2, "design": "plain", "accent": "#12345"})),
            Err(StoredError::Invalid)
        );
        assert_eq!(
            Signature::from_stored(&json!({"forNew": true})),
            Err(StoredError::Invalid)
        );
    }

    #[test]
    fn accents() {
        assert_eq!(Accent::parse("teal"), Some(Accent::Preset(Preset::Teal)));
        assert_eq!(
            Accent::parse("#2F8F5B"),
            Some(Accent::Custom(Rgb::new(0x2f, 0x8f, 0x5b)))
        );
        for bad in ["#fff", "red", "#2f8f5", "rgb(1,2,3)", ""] {
            assert_eq!(Accent::parse(bad), None, "{bad}");
        }
    }
}
