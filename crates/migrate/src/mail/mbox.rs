//! The mbox splitter: a stream over one mbox file that gives one message at a time, with the
//! offsets of its `From ` line and of the next one. It never holds more than one message, and
//! never more than the caller's limit of it.
//!
//! A `From ` line starts a message when it starts the file, when it follows an empty line and
//! looks like a `From_` line (a sender and a time), or anywhere when it is a full `From_` line
//! (a sender with no spaces and an `asctime` date). Most apps write the empty line, but old
//! files and files joined by hand do not, and every other reader splits them too. A body line
//! that starts with "From " is escaped by every writer; the time and date checks catch the
//! rest. `>From `, `>>From `… lose one `>` (mboxrd); an mboxo file reads the
//! same way. `Content-Length` is not read: apps write it wrong.

use std::io::{self, BufRead, BufReader, Read};

/// The longest `From_` line. A longer line is a body line.
const HEAD: usize = 1024;

/// One message's place in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Span {
    /// The offset of its `From ` line (or of the stray data at the start of a file).
    pub(crate) start: u64,
    /// The offset of the next message's `From ` line, or the file's end.
    pub(crate) end: u64,
    /// The message was longer than the limit: the body holds only its start.
    pub(crate) overflow: bool,
    /// It starts with a `From ` line. `false`: data before the first `From ` line.
    pub(crate) from_line: bool,
}

pub(crate) struct Mbox<R> {
    input: BufReader<R>,
    /// The offset of the next unread byte.
    pos: u64,
    /// The next message's `From ` line, read already, at this offset.
    next_start: Option<u64>,
    /// The first bytes of the last line read.
    head: Vec<u8>,
}

/// What [`Mbox::line`] read.
struct Line {
    len: u64,
    /// The whole line is in `head`.
    short: bool,
    /// Every byte went into the body.
    stored: bool,
}

impl<R: Read> Mbox<R> {
    /// A splitter over `input`, which is at `offset` of the file: 0, or a `next` offset that
    /// an earlier read gave.
    pub(crate) fn new(input: R, offset: u64) -> Self {
        Mbox {
            input: BufReader::with_capacity(64 * 1024, input),
            pos: offset,
            next_start: None,
            head: Vec::with_capacity(HEAD),
        }
    }

    /// The next message, unescaped, into `body` (cleared first), at most `limit` bytes of it.
    /// `None` at the end of the file.
    pub(crate) fn next(&mut self, body: &mut Vec<u8>, limit: usize) -> io::Result<Option<Span>> {
        body.clear();
        let mut overflow = false;
        let mut blank_before: Option<u64> = None;
        let (start, from_line) = match self.next_start.take() {
            Some(start) => (start, true),
            None => {
                let start = self.pos;
                let line = self.line(body, limit)?;
                if line.len == 0 {
                    return Ok(None);
                }
                if line.short && self.head.starts_with(b"From ") {
                    body.clear();
                    (start, true)
                } else {
                    overflow |= !line.stored;
                    blank_before = is_blank(&self.head, line.len).then_some(line.len);
                    (start, false)
                }
            }
        };
        loop {
            let line_start = self.pos;
            let body_start = body.len();
            let line = self.line(body, limit)?;
            if line.len == 0 {
                break;
            }
            let starts = if blank_before.is_some() {
                is_from_line(&self.head)
            } else {
                is_full_from_line(&self.head)
            };
            if line.short && starts {
                body.truncate(body_start);
                self.next_start = Some(line_start);
                break;
            }
            overflow |= !line.stored;
            if is_escaped_from(&self.head) && body.len() > body_start {
                body.remove(body_start);
            }
            blank_before = is_blank(&self.head, line.len).then_some(line.len);
        }
        // The empty line before the next `From ` line, or at the file's end, is the mbox's.
        if let Some(len) = blank_before
            && !overflow
        {
            body.truncate(body.len().saturating_sub(len as usize));
        }
        let end = self.next_start.unwrap_or(self.pos);
        Ok(Some(Span {
            start,
            end,
            overflow,
            from_line,
        }))
    }

    /// Reads one line: its first [`HEAD`] bytes to `head`, and as much of it as fits under
    /// `limit` to `body`.
    fn line(&mut self, body: &mut Vec<u8>, limit: usize) -> io::Result<Line> {
        self.head.clear();
        let mut len = 0u64;
        let mut stored = true;
        loop {
            let (used, done) = {
                let buf = match self.input.fill_buf() {
                    Ok(buf) => buf,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                };
                if buf.is_empty() {
                    break;
                }
                let (chunk, done) = match memchr::memchr(b'\n', buf) {
                    Some(i) => (&buf[..=i], true),
                    None => (buf, false),
                };
                if self.head.len() < HEAD {
                    let take = (HEAD - self.head.len()).min(chunk.len());
                    self.head.extend_from_slice(&chunk[..take]);
                }
                let room = limit.saturating_sub(body.len());
                if room < chunk.len() {
                    stored = false;
                }
                body.extend_from_slice(&chunk[..room.min(chunk.len())]);
                (chunk.len(), done)
            };
            self.input.consume(used);
            len += used as u64;
            if done {
                break;
            }
        }
        self.pos += len;
        Ok(Line {
            len,
            short: len <= HEAD as u64,
            stored,
        })
    }
}

fn is_blank(head: &[u8], len: u64) -> bool {
    (len == 1 && head == b"\n") || (len == 2 && head == b"\r\n")
}

/// `>From `, `>>From `…: a body line that a writer escaped.
fn is_escaped_from(head: &[u8]) -> bool {
    let rest = head.iter().position(|b| *b != b'>').map(|i| &head[i..]);
    head.first() == Some(&b'>') && rest.is_some_and(|r| r.starts_with(b"From "))
}

/// A `From_` line: "From ", a sender, and a time (`12:34`) after it.
pub(crate) fn is_from_line(line: &[u8]) -> bool {
    let Some(rest) = line.strip_prefix(b"From ") else {
        return false;
    };
    let rest = super::headers::trim_line_end(rest);
    if rest.first().is_none_or(|b| b.is_ascii_whitespace()) {
        return false;
    }
    rest.windows(4).any(|w| {
        w[0].is_ascii_digit() && w[1] == b':' && w[2].is_ascii_digit() && w[3].is_ascii_digit()
    })
}

/// A full `From_` line: "From ", a sender with no spaces, and an `asctime` date
/// ("Mon Jan  1 00:00:00 2024"), with a zone after the time or the year (Google Takeout writes
/// "Mon Jan 01 00:00:00 +0000 2024").
pub(crate) fn is_full_from_line(line: &[u8]) -> bool {
    let Some(rest) = line.strip_prefix(b"From ") else {
        return false;
    };
    let Ok(rest) = std::str::from_utf8(super::headers::trim_line_end(rest)) else {
        return false;
    };
    let mut words = rest.split_ascii_whitespace();
    if rest.starts_with(|c: char| c.is_ascii_whitespace()) || words.next().is_none() {
        return false;
    }
    let mut date: Vec<&str> = words.collect();
    if date.len() == 6 {
        let zone = if is_zone(date[4]) { 4 } else { 5 };
        if !is_zone(date[zone]) {
            return false;
        }
        date.remove(zone);
    }
    let [day, month, number, time, year] = date[..] else {
        return false;
    };
    const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let digits = |s: &str, min: usize, max: usize| {
        (min..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
    };
    let clock: Vec<&str> = time.split(':').collect();
    DAYS.contains(&day)
        && MONTHS.contains(&month)
        && digits(number, 1, 2)
        && (2..=3).contains(&clock.len())
        && clock.iter().all(|part| digits(part, 2, 2))
        && digits(year, 4, 4)
}

/// A time zone: `+0100`, `-0500`, or a name (`UTC`, `GMT`, `EST`).
fn is_zone(word: &str) -> bool {
    let bytes = word.as_bytes();
    match bytes.first() {
        Some(b'+' | b'-') => bytes.len() == 5 && bytes[1..].iter().all(u8::is_ascii_digit),
        _ => (1..=5).contains(&bytes.len()) && bytes.iter().all(u8::is_ascii_uppercase),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(data: &[u8], limit: usize) -> Vec<(Vec<u8>, Span)> {
        let mut mbox = Mbox::new(data, 0);
        let mut out = Vec::new();
        let mut body = Vec::new();
        while let Some(span) = mbox.next(&mut body, limit).unwrap() {
            out.push((body.clone(), span));
        }
        out
    }

    #[test]
    fn splits_unescapes_and_keeps_line_ends() {
        let data = b"From - Mon Jan  1 00:00:00 2024\nSubject: a\n\n>From here\n>>From there\nFrom inside a paragraph 10:00\n\n\
From b@example.com Tue Jan  2 10:00:00 2024\r\nSubject: b\r\n\r\nbody\r\n\n\
From c@example.com Tue Jan  2 10:00:00 2024\nSubject: c\n\nFrom the start, no time\n";
        let parts = split(data, usize::MAX);
        assert_eq!(parts.len(), 3);
        assert_eq!(
            parts[0].0,
            b"Subject: a\n\nFrom here\n>From there\nFrom inside a paragraph 10:00\n"
        );
        assert_eq!(parts[1].0, b"Subject: b\r\n\r\nbody\r\n");
        assert_eq!(parts[2].0, b"Subject: c\n\nFrom the start, no time\n");
        assert_eq!(parts[0].1.start, 0);
        assert_eq!(parts[0].1.end, parts[1].1.start);
        assert_eq!(parts[2].1.end, data.len() as u64);
        assert!(parts.iter().all(|(_, s)| s.from_line && !s.overflow));
    }

    #[test]
    fn a_full_from_line_starts_a_message_without_an_empty_line() {
        let data = b"From - Mon Jan  1 00:00:00 2024\nSubject: one\n\nbody one\n\
From - Mon Jan  1 00:00:01 2024\nSubject: two\n\nbody two\n\
From me 10:00 is a body line\n\
From 1745@xxx Wed Jun 01 12:00:00 +0000 2022\nSubject: three\n\nbody three\n";
        let parts = split(data, usize::MAX);
        let bodies: Vec<&[u8]> = parts.iter().map(|(b, _)| b.as_slice()).collect();
        assert_eq!(
            bodies,
            [
                &b"Subject: one\n\nbody one\n"[..],
                b"Subject: two\n\nbody two\nFrom me 10:00 is a body line\n",
                b"Subject: three\n\nbody three\n",
            ]
        );
    }

    #[test]
    fn full_from_lines() {
        for line in [
            &b"From - Mon Jan  1 00:00:00 2024\n"[..],
            b"From a@example.com Tue Jan 2 10:00 2024\r\n",
            b"From x Sat Jan  3 01:05:34 1996 +0000\n",
            b"From x Wed Jun 01 12:00:00 +0000 2022\n",
            b"From MAILER-DAEMON Fri Jul  8 12:08:34 2011 UTC\n",
        ] {
            assert!(is_full_from_line(line), "{}", String::from_utf8_lossy(line));
        }
        for line in [
            &b"From me 10:00\n"[..],
            b"From  Mon Jan  1 00:00:00 2024\n",
            b"From the shop on Mon Jan  1 00:00:00 2024\n",
            b"From x Mon Jan  1 00:00:00 2024 and more\n",
            b"From x Mon Foo  1 00:00:00 2024\n",
            b"From x Mon Jan  1 0:00:00 2024\n",
            b"From x Mon Jan  1 00:00:00 24\n",
            b"From x Mon Jan  1 00:00:00 +01 2024\n",
            b"From x\n",
        ] {
            assert!(
                !is_full_from_line(line),
                "{}",
                String::from_utf8_lossy(line)
            );
        }
    }

    #[test]
    fn resumes_at_a_next_offset() {
        let data = b"From a 00:00\n\none\n\nFrom b 00:00\n\ntwo\n\nFrom c 00:00\n\nthree\n";
        let parts = split(data, usize::MAX);
        let offset = parts[1].1.start;
        let mut mbox = Mbox::new(&data[offset as usize..], offset);
        let mut body = Vec::new();
        let span = mbox.next(&mut body, usize::MAX).unwrap().unwrap();
        assert_eq!(body, b"\ntwo\n");
        assert_eq!(span, parts[1].1);
    }

    #[test]
    fn limit_and_stray_data() {
        let data = b"junk before\n\nFrom a 00:00\n\n0123456789\n";
        let parts = split(data, 4);
        assert_eq!(parts.len(), 2);
        assert!(!parts[0].1.from_line);
        assert!(parts[1].1.overflow);
        assert_eq!(parts[1].0, b"\n012");
        assert_eq!(split(b"", 10).len(), 0);
        let one_line = split(b"0123456789\n", 4);
        assert_eq!(one_line.len(), 1);
        assert!(one_line[0].1.overflow && !one_line[0].1.from_line);
    }
}
