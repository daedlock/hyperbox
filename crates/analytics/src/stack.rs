//! A crash's, a hang's or a panic's stack as it goes out (docs/adr/0026): instruction addresses,
//! the modules that hold them by their build IDs, the exported names of library frames, a
//! panic's static text and the last events before it. No path, no formatted text, no memory
//! but the code addresses. The Worker checks the same rules (`stack` in `schema.ts`) and turns it
//! into PostHog's `$exception_list` and `$debug_images`; PostHog names our own frames from the
//! symbols each release uploads.

use hyperbox_crash::{Kind, Stack};
use serde_json::{Value, json};

/// The most frames sent, innermost first: a deep recursion keeps where it ended.
pub const MAX_FRAMES: usize = 64;
/// The most modules: only those that hold a sent frame go.
pub const MAX_IMAGES: usize = 32;
/// The most events before it.
pub const MAX_RECENT: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackReport(Stack);

impl StackReport {
    pub fn new(stack: Stack) -> StackReport {
        StackReport(stack)
    }

    pub fn kind(&self) -> Kind {
        self.0.kind
    }

    pub(crate) fn json(&self) -> Value {
        let s = &self.0;
        let frames = &s.frames[..s.frames.len().min(MAX_FRAMES)];
        let mut images: Vec<&hyperbox_crash::Module> = Vec::new();
        let frames: Vec<Value> = frames
            .iter()
            .map(|f| {
                let image = s.module_of(f).filter(|m| image_ok(m)).and_then(|m| {
                    match images.iter().position(|i| *i == m) {
                        Some(at) => Some(at),
                        None if images.len() < MAX_IMAGES => {
                            images.push(m);
                            Some(images.len() - 1)
                        }
                        None => None,
                    }
                });
                let mut frame = json!({ "addr": format!("0x{:x}", f.addr) });
                if let Some(at) = image {
                    frame["image"] = json!(at);
                }
                if let Some(name) = f.function.as_deref().filter(|n| text_ok(n, 200)) {
                    frame["function"] = json!(name);
                }
                frame
            })
            .collect();
        let images: Vec<Value> = images
            .iter()
            .map(|m| {
                let mut image = json!({
                    "type": m.kind.as_str(),
                    "debug_id": m.debug_id,
                    "addr": format!("0x{:x}", m.base),
                    "size": m.size,
                    "vmaddr": format!("0x{:x}", m.vmaddr),
                    "file": m.file,
                });
                if let Some(code) = &m.code_id {
                    image["code_id"] = json!(code);
                }
                image
            })
            .collect();
        let recent: Vec<Value> = s
            .crumbs
            .iter()
            .rev()
            .filter(|c| crumb_ok(&c.name) && c.at <= s.at)
            .take(MAX_RECENT)
            .map(|c| json!({ "event": c.name, "ago_s": (s.at - c.at) / 1000 }))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let mut out = json!({
            "kind": s.kind.as_str(),
            "thread": if s.gui_thread { "gui" } else { "other" },
            "frames": frames,
            "images": images,
            "recent": recent,
        });
        if let Some(name) = s.signal.and_then(hyperbox_crash::signal_name) {
            out["signal"] = json!(name);
        }
        if let Some(message) = s.message.as_deref().filter(|m| text_ok(m, 200)) {
            out["message"] = json!(message);
        }
        out
    }
}

/// Printable ASCII on one line, at most `max` bytes.
fn text_ok(text: &str, max: usize) -> bool {
    (1..=max).contains(&text.len()) && text.bytes().all(|b| (b' '..=b'~').contains(&b))
}

/// A module's ID and file name: a UUID, a hex build ID and a plain file name.
fn image_ok(m: &hyperbox_crash::Module) -> bool {
    let uuid = m.debug_id.len() == 36
        && m.debug_id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b'-');
    let code = m
        .code_id
        .as_ref()
        .is_none_or(|c| (2..=80).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_hexdigit()));
    let file = (1..=80).contains(&m.file.len())
        && m.file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b));
    uuid && code && file
}

/// An event name (`app.mail.thread.opened`) or a screen (`app.screen.mail`).
fn crumb_ok(name: &str) -> bool {
    name.starts_with("app.")
        && name.len() <= 60
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b == b'.' || b == b'_')
}
