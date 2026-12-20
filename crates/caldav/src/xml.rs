//! A strict, small XML reader for WebDAV answers: the whole body becomes a tree of elements
//! with resolved namespaces. The body is untrusted server input, so the reader never panics,
//! refuses a DOCTYPE (no entity tricks), an undeclared prefix, a mismatched end tag, a second
//! root and bytes that are not UTF-8, and stops at a depth and an element count.

use hyperbox_core::contract::Result;
use quick_xml::NsReader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{Namespace, ResolveResult};

use crate::error;

/// Deeper than any WebDAV answer; stops a body that only nests.
const MAX_DEPTH: usize = 64;
/// A multistatus of 100 objects has about 1,000 elements.
const MAX_ELEMENTS: usize = 1 << 20;
/// More than any WebDAV element has (with its namespace declarations). quick-xml's own
/// duplicate check is quadratic, so the reader counts first and checks duplicates itself.
const MAX_ATTRIBUTES: usize = 32;

/// The namespaces this crate reads. Every other namespace is `Other`, so a name in it never
/// matches a property this crate asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ns {
    Dav,
    CalDav,
    /// `calendar-color`.
    Apple,
    /// `getctag`.
    CalendarServer,
    Other,
}

#[derive(Debug)]
pub(crate) struct Element {
    ns: Ns,
    name: String,
    /// Local name and value; this crate reads no namespaced attribute.
    attributes: Vec<(String, String)>,
    children: Vec<Element>,
    text: String,
}

impl Element {
    pub(crate) fn is(&self, ns: Ns, name: &str) -> bool {
        self.ns == ns && self.name == name
    }

    pub(crate) fn child(&self, ns: Ns, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.is(ns, name))
    }

    pub(crate) fn children<'a>(
        &'a self,
        ns: Ns,
        name: &'a str,
    ) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.is(ns, name))
    }

    /// The text as sent: calendar data keeps its line ends.
    pub(crate) fn raw_text(&self) -> &str {
        &self.text
    }

    pub(crate) fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The text without the whitespace around it.
    pub(crate) fn text(&self) -> &str {
        self.text.trim()
    }
}

pub(crate) fn parse(body: &[u8]) -> Result<Element> {
    let text = std::str::from_utf8(body).map_err(|_| error::unreadable())?;
    let mut reader = NsReader::from_str(text);
    let mut stack: Vec<Element> = Vec::new();
    let mut root = None;
    let mut count = 0;
    loop {
        let (ns, event) = reader
            .read_resolved_event()
            .map_err(|_| error::unreadable())?;
        match event {
            Event::Start(start) => {
                within_limits(&mut count, stack.len())?;
                stack.push(element(ns, &start)?);
            }
            Event::Empty(start) => {
                within_limits(&mut count, stack.len())?;
                close(&mut stack, &mut root, element(ns, &start)?)?;
            }
            Event::End(_) => {
                let done = stack.pop().ok_or_else(error::unreadable)?;
                close(&mut stack, &mut root, done)?;
            }
            Event::Text(t) => {
                let t = t.xml10_content().map_err(|_| error::unreadable())?;
                push_text(&mut stack, &t)?;
            }
            Event::CData(c) => {
                let c = c.decode().map_err(|_| error::unreadable())?;
                push_text(&mut stack, &c)?;
            }
            Event::GeneralRef(r) => {
                let resolved = if r.is_char_ref() {
                    r.resolve_char_ref().ok().flatten().map(|c| c.to_string())
                } else {
                    let name = r.decode().map_err(|_| error::unreadable())?;
                    resolve_predefined_entity(&name).map(str::to_owned)
                };
                push_text(&mut stack, &resolved.ok_or_else(error::unreadable)?)?;
            }
            Event::DocType(_) => return Err(error::unreadable()),
            Event::Comment(_) | Event::Decl(_) | Event::PI(_) => {}
            Event::Eof => break,
        }
    }
    if !stack.is_empty() {
        return Err(error::unreadable());
    }
    root.ok_or_else(error::unreadable)
}

fn element(ns: ResolveResult<'_>, start: &BytesStart<'_>) -> Result<Element> {
    let ns = match ns {
        ResolveResult::Bound(Namespace(b"DAV:")) => Ns::Dav,
        ResolveResult::Bound(Namespace(b"urn:ietf:params:xml:ns:caldav")) => Ns::CalDav,
        ResolveResult::Bound(Namespace(b"http://apple.com/ns/ical/")) => Ns::Apple,
        ResolveResult::Bound(Namespace(b"http://calendarserver.org/ns/")) => Ns::CalendarServer,
        ResolveResult::Bound(_) | ResolveResult::Unbound => Ns::Other,
        ResolveResult::Unknown(_) => return Err(error::unreadable()),
    };
    let name = std::str::from_utf8(start.local_name().as_ref())
        .map_err(|_| error::unreadable())?
        .to_owned();
    let mut attributes: Vec<(String, String)> = Vec::new();
    // Qualified names, as written: `p:x` and `q:x` are two attributes, and so are `xmlns:a`
    // and `a`.
    let mut seen: Vec<Vec<u8>> = Vec::new();
    for (n, attribute) in start.attributes().with_checks(false).enumerate() {
        if n >= MAX_ATTRIBUTES {
            return Err(error::unreadable());
        }
        let attribute = attribute.map_err(|_| error::unreadable())?;
        if seen.iter().any(|q| q.as_slice() == attribute.key.as_ref()) {
            return Err(error::unreadable());
        }
        seen.push(attribute.key.as_ref().to_vec());
        let key = std::str::from_utf8(attribute.key.local_name().as_ref())
            .map_err(|_| error::unreadable())?
            .to_owned();
        let value = attribute
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(|_| error::unreadable())?
            .into_owned();
        attributes.push((key, value));
    }
    Ok(Element {
        ns,
        name,
        attributes,
        children: Vec::new(),
        text: String::new(),
    })
}

/// Counts one more element at `depth`.
fn within_limits(count: &mut usize, depth: usize) -> Result<()> {
    *count += 1;
    if *count > MAX_ELEMENTS || depth >= MAX_DEPTH {
        return Err(error::unreadable());
    }
    Ok(())
}

fn close(stack: &mut [Element], root: &mut Option<Element>, done: Element) -> Result<()> {
    match stack.last_mut() {
        Some(parent) => parent.children.push(done),
        None if root.is_none() => *root = Some(done),
        None => return Err(error::unreadable()),
    }
    Ok(())
}

/// Text outside the root may only be white space.
fn push_text(stack: &mut [Element], text: &str) -> Result<()> {
    match stack.last_mut() {
        Some(top) => top.text.push_str(text),
        None if text.trim().is_empty() => {}
        None => return Err(error::unreadable()),
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const MULTISTATUS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<!-- a comment -->
<multistatus xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav" xmlns:A="http://apple.com/ns/ical/">
  <response>
    <href>/cal/home/</href>
    <propstat>
      <prop>
        <displayname>Work &amp; life &#x2014; <![CDATA[<b>]]></displayname>
        <A:calendar-color>#FF2968FF</A:calendar-color>
        <C:supported-calendar-component-set><C:comp name="VEVENT"/></C:supported-calendar-component-set>
        <x:other xmlns:x="urn:example">ignored</x:other>
      </prop>
      <status>HTTP/1.1 200 OK</status>
    </propstat>
  </response>
</multistatus>"#;

    #[test]
    fn reads_namespaces_entities_cdata_and_attributes() {
        let root = parse(MULTISTATUS.as_bytes()).unwrap();
        assert!(root.is(Ns::Dav, "multistatus"));
        let prop = root
            .child(Ns::Dav, "response")
            .and_then(|r| r.child(Ns::Dav, "propstat"))
            .and_then(|p| p.child(Ns::Dav, "prop"))
            .unwrap();
        assert_eq!(
            prop.child(Ns::Dav, "displayname").unwrap().text(),
            "Work & life \u{2014} <b>"
        );
        assert_eq!(
            prop.child(Ns::Apple, "calendar-color").unwrap().text(),
            "#FF2968FF"
        );
        let comp = prop
            .child(Ns::CalDav, "supported-calendar-component-set")
            .and_then(|s| s.child(Ns::CalDav, "comp"))
            .unwrap();
        assert_eq!(comp.attribute("name"), Some("VEVENT"));
        // A name in another namespace never matches a DAV name.
        assert!(prop.child(Ns::Dav, "other").is_none());
    }

    #[test]
    fn refuses_what_is_not_one_well_formed_document() {
        let refused = [
            "",
            "   ",
            "<a xmlns=\"DAV:\">",
            "<a></b>",
            "</a>",
            "<a/><b/>",
            "<a/>text",
            "<x:a/>",
            "<a>&unknown;</a>",
            "<a>&#0;</a>",
            "<!DOCTYPE a [<!ENTITY e \"boom\">]><a>&e;</a>",
            "<!DOCTYPE a><a/>",
            "<a b=\"1\" b=\"2\"/>",
        ];
        for body in refused {
            assert!(parse(body.as_bytes()).is_err(), "{body:?}");
        }
        assert!(parse(b"<a>\xff</a>").is_err());
    }

    #[test]
    fn an_element_with_too_many_attributes_is_refused_at_once() {
        let fits: String = (0..MAX_ATTRIBUTES)
            .map(|n| format!(" a{n}=\"1\""))
            .collect();
        assert!(parse(format!("<x{fits}/>").as_bytes()).is_ok());
        let many: String = (0..40_000).map(|n| format!(" a{n}=\"1\"")).collect();
        let start = std::time::Instant::now();
        assert!(parse(format!("<x{many}/>").as_bytes()).is_err());
        // The quadratic check took about 1 s here in a release build.
        assert!(start.elapsed() < std::time::Duration::from_millis(200));
        let declarations: String = (0..40_000)
            .map(|n| format!(" xmlns:p{n}=\"urn:x:{n}\""))
            .collect();
        let start = std::time::Instant::now();
        assert!(parse(format!("<x{declarations}><y/><y/></x>").as_bytes()).is_err());
        assert!(start.elapsed() < std::time::Duration::from_millis(200));
    }

    #[test]
    fn attributes_differ_by_their_qualified_name() {
        let two_prefixes = r#"<a xmlns:p="urn:p" xmlns:q="urn:q" p:x="1" q:x="2"/>"#;
        assert!(parse(two_prefixes.as_bytes()).is_ok());
        let prefix_and_name = r#"<a xmlns:a="urn:a" a="1"/>"#;
        assert!(parse(prefix_and_name.as_bytes()).is_ok());
        assert!(parse(br#"<a p:x="1" p:x="2" xmlns:p="urn:p"/>"#).is_err());
    }

    #[test]
    fn stops_at_the_depth_limit() {
        let deep = "<a>".repeat(MAX_DEPTH + 1) + &"</a>".repeat(MAX_DEPTH + 1);
        assert!(parse(deep.as_bytes()).is_err());
        let fits = "<a>".repeat(MAX_DEPTH) + &"</a>".repeat(MAX_DEPTH);
        assert!(parse(fits.as_bytes()).is_ok());
    }

    /// A small deterministic generator, so a failing case can be run again.
    pub(crate) struct Rng(u64);

    impl Rng {
        pub(crate) fn new(seed: u64) -> Self {
            Self(seed.max(1))
        }

        pub(crate) fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }

    /// Broken copies of `body`: every cut, and random byte changes, inserts and swaps.
    pub(crate) fn broken(body: &str, rounds: usize) -> Vec<Vec<u8>> {
        const BYTES: &[u8] = b"<>/&;#x:=\"' \0\xff\xc3!?[]-";
        let bytes = body.as_bytes();
        let mut out: Vec<Vec<u8>> = (0..bytes.len()).map(|n| bytes[..n].to_vec()).collect();
        let mut rng = Rng::new(0x5eed);
        for _ in 0..rounds {
            let mut b = bytes.to_vec();
            for _ in 0..1 + rng.below(4) {
                let at = rng.below(b.len());
                match rng.below(3) {
                    0 => b[at] = BYTES[rng.below(BYTES.len())],
                    1 => b.insert(at, BYTES[rng.below(BYTES.len())]),
                    _ => {
                        let other = rng.below(b.len());
                        b.swap(at, other);
                    }
                }
            }
            out.push(b);
        }
        out
    }

    #[test]
    fn broken_xml_never_panics() {
        for body in broken(MULTISTATUS, 20_000) {
            let _ = parse(&body);
        }
    }
}
