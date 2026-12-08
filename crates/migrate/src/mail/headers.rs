//! The status headers that mbox apps write into a message: read for its flags, then removed,
//! so one message with two read states is the same bytes (docs/adr/0027).

use hyperbox_core::contract::model::Flags;

/// The headers that hold a mail app's state, not the message's (lowercase).
pub(crate) const STATUS_HEADERS: [&str; 5] = [
    "status",
    "x-status",
    "x-mozilla-status",
    "x-mozilla-status2",
    "x-mozilla-keys",
];

/// `X-Mozilla-Status` bits.
pub(crate) const MOZ_READ: u32 = 0x1;
pub(crate) const MOZ_REPLIED: u32 = 0x2;
pub(crate) const MOZ_MARKED: u32 = 0x4;
pub(crate) const MOZ_EXPUNGED: u32 = 0x8;

/// What the status headers said.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Status {
    pub(crate) mozilla: Option<u32>,
    pub(crate) status: Option<String>,
    pub(crate) x_status: Option<String>,
}

impl Status {
    /// The message was deleted in Thunderbird and waits for a compact.
    pub(crate) fn expunged(&self) -> bool {
        self.mozilla.is_some_and(|bits| bits & MOZ_EXPUNGED != 0)
    }

    /// The mutt and Evolution mark for a deleted message.
    pub(crate) fn deleted(&self) -> bool {
        self.x_status.as_deref().is_some_and(|x| x.contains('D'))
    }

    /// The flags: `X-Mozilla-Status` when present, else `Status` and `X-Status`. `None` when
    /// no header says anything.
    pub(crate) fn flags(&self) -> Option<Flags> {
        let x = self.x_status.as_deref().unwrap_or("");
        let draft = x.contains('T');
        if let Some(bits) = self.mozilla {
            return Some(Flags {
                seen: bits & MOZ_READ != 0,
                starred: bits & MOZ_MARKED != 0,
                answered: bits & MOZ_REPLIED != 0,
                draft,
            });
        }
        if self.status.is_none() && self.x_status.is_none() {
            return None;
        }
        Some(Flags {
            seen: self.status.as_deref().is_some_and(|s| s.contains('R')),
            starred: x.contains('F'),
            answered: x.contains('A'),
            draft,
        })
    }
}

/// The message without its status headers, and what they said. Only whole header lines (with
/// their folded lines) of the header section go; every other byte stays.
pub(crate) fn strip_status(raw: &[u8]) -> (Vec<u8>, Status) {
    let mut status = Status::default();
    let mut out = Vec::with_capacity(raw.len());
    let mut at = 0;
    // Whether the header line being copied is a status header that goes.
    let mut dropping = false;
    while at < raw.len() {
        let end = memchr::memchr(b'\n', &raw[at..]).map_or(raw.len(), |i| at + i + 1);
        let line = &raw[at..end];
        let content = trim_line_end(line);
        if content.is_empty() {
            // The end of the header section: the body is copied as it is.
            out.extend_from_slice(&raw[at..]);
            return (out, status);
        }
        let folded = matches!(line[0], b' ' | b'\t');
        if !folded {
            dropping = false;
            if let Some(colon) = memchr::memchr(b':', content) {
                let name = String::from_utf8_lossy(&content[..colon])
                    .trim()
                    .to_ascii_lowercase();
                if STATUS_HEADERS.contains(&name.as_str()) {
                    dropping = true;
                    let value = String::from_utf8_lossy(&content[colon + 1..])
                        .trim()
                        .to_owned();
                    status.read(&name, &value);
                }
            }
        }
        if !dropping {
            out.extend_from_slice(line);
        }
        at = end;
    }
    (out, status)
}

impl Status {
    fn read(&mut self, name: &str, value: &str) {
        match name {
            "x-mozilla-status" if self.mozilla.is_none() => {
                self.mozilla = u32::from_str_radix(value, 16).ok();
            }
            "status" => {
                self.status.get_or_insert_with(|| value.to_owned());
            }
            "x-status" => {
                self.x_status.get_or_insert_with(|| value.to_owned());
            }
            _ => {}
        }
    }
}

pub(crate) fn trim_line_end(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}

/// The status headers for these flags, to write in an mbox. `Status` starts with `O`, as
/// Evolution's reader skips the first letter.
pub(crate) fn status_lines(flags: Flags, eol: &[u8]) -> Vec<u8> {
    let mut bits = 0;
    if flags.seen {
        bits |= MOZ_READ;
    }
    if flags.answered {
        bits |= MOZ_REPLIED;
    }
    if flags.starred {
        bits |= MOZ_MARKED;
    }
    let mut out = Vec::new();
    out.extend_from_slice(format!("X-Mozilla-Status: {bits:04x}").as_bytes());
    out.extend_from_slice(eol);
    out.extend_from_slice(b"X-Mozilla-Status2: 00000000");
    out.extend_from_slice(eol);
    out.extend_from_slice(if flags.seen {
        b"Status: OR"
    } else {
        b"Status: O"
    });
    out.extend_from_slice(eol);
    let mut x = String::new();
    if flags.answered {
        x.push('A');
    }
    if flags.starred {
        x.push('F');
    }
    if flags.draft {
        x.push('T');
    }
    if !x.is_empty() {
        out.extend_from_slice(b"X-Status: ");
        out.extend_from_slice(x.as_bytes());
        out.extend_from_slice(eol);
    }
    out
}

/// The line end of the message's first line: status lines written into it use the same.
pub(crate) fn line_end(raw: &[u8]) -> &'static [u8] {
    match memchr::memchr(b'\n', raw) {
        Some(i) if i > 0 && raw[i - 1] == b'\r' => b"\r\n",
        _ => b"\n",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_only_status_headers() {
        let raw =
            b"From: a@example.com\r\nX-Mozilla-Status: 0005\r\nX-Mozilla-Status2: 00000000\r\n\
X-Mozilla-Keys:                    \r\n  $label1\r\nSubject: Status: here\r\nStatus: RO\r\n\r\n\
Status: body line\r\n";
        let (out, status) = strip_status(raw);
        assert_eq!(
            out,
            b"From: a@example.com\r\nSubject: Status: here\r\n\r\nStatus: body line\r\n"
        );
        assert_eq!(status.mozilla, Some(5));
        assert_eq!(
            status.flags(),
            Some(Flags {
                seen: true,
                starred: true,
                answered: false,
                draft: false
            })
        );
    }

    #[test]
    fn status_and_x_status() {
        let (_, status) = strip_status(b"Status: O\nX-Status: AFT\n\nbody");
        assert_eq!(
            status.flags(),
            Some(Flags {
                seen: false,
                starred: true,
                answered: true,
                draft: true
            })
        );
        let (out, status) = strip_status(b"Subject: x\n\nbody");
        assert_eq!(out, b"Subject: x\n\nbody");
        assert_eq!(status.flags(), None);
    }

    #[test]
    fn written_lines_read_back() {
        for bits in 0..16u8 {
            let flags = Flags {
                seen: bits & 1 != 0,
                starred: bits & 2 != 0,
                answered: bits & 4 != 0,
                draft: bits & 8 != 0,
            };
            let mut raw = status_lines(flags, b"\n");
            raw.extend_from_slice(b"Subject: x\n\nbody\n");
            let (out, status) = strip_status(&raw);
            assert_eq!(out, b"Subject: x\n\nbody\n");
            assert_eq!(status.flags(), Some(flags));
        }
    }
}
