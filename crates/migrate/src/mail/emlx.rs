//! Apple Mail's `.emlx`: a line with the message's byte count, the message, then an XML
//! property list with the flags. A `.partial.emlx` holds the message without its attachment
//! bodies; Apple Mail keeps each one in `Attachments/<id>/<part>/<file name>` beside the
//! `Messages` folder, and Hyperbox puts them back.

use crate::config::plist;
use hyperbox_core::contract::model::Flags;
use std::path::{Path, PathBuf};

/// The flag bits of the plist (Mozilla's `nsEmlxHelperUtils.h`).
const READ: i64 = 1 << 0;
const DELETED: i64 = 1 << 1;
const ANSWERED: i64 = 1 << 2;
const FLAGGED: i64 = 1 << 4;
const DRAFT: i64 = 1 << 6;

pub(crate) struct Emlx<'a> {
    pub(crate) message: &'a [u8],
    /// `None` when the plist is missing or does not parse.
    pub(crate) flags: Option<Flags>,
    pub(crate) deleted: bool,
}

/// Splits an `.emlx` file. `None` when the count line is wrong.
pub(crate) fn split(bytes: &[u8]) -> Option<Emlx<'_>> {
    let line_end = memchr::memchr(b'\n', bytes)?;
    let count: usize = std::str::from_utf8(&bytes[..line_end])
        .ok()?
        .trim()
        .parse()
        .ok()?;
    let start = line_end + 1;
    let end = start.checked_add(count)?;
    let message = bytes.get(start..end)?;
    let bits = plist::top_integer(&bytes[end..], "flags");
    Some(Emlx {
        message,
        flags: bits.map(|bits| Flags {
            seen: bits & READ != 0,
            starred: bits & FLAGGED != 0,
            answered: bits & ANSWERED != 0,
            draft: bits & DRAFT != 0,
        }),
        deleted: bits.is_some_and(|bits| bits & DELETED != 0),
    })
}

/// The message id of `123.partial.emlx`, when the file is a partial one.
pub(crate) fn partial_id(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()?.strip_suffix(".partial.emlx")
}

/// The attachment folder of a partial message: `Attachments/<id>` beside its `Messages`.
pub(crate) fn attachments_dir(path: &Path, id: &str) -> Option<std::path::PathBuf> {
    Some(path.parent()?.parent()?.join("Attachments").join(id))
}

/// One leaf part of a message.
struct Leaf {
    /// The IMAP part number ("2", "1.3").
    number: String,
    /// Where its body is: empty for a part whose body Apple Mail moved out.
    body: std::ops::Range<usize>,
    encoding: String,
    /// Apple Mail wrote the size of a body it moved out.
    moved: bool,
}

/// Why a partial message was not put back together.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Rebuild {
    /// These parts' files are missing: the message is kept as a problem, never with invented
    /// bytes.
    Missing(Vec<String>),
    /// This attachment file makes the message larger than the limit. It is not read.
    TooLarge { file: PathBuf, length: u64 },
}

/// The message with each moved attachment body put back. Memory stays under a few times
/// `limit`: a file that cannot fit is never read.
pub(crate) fn rebuild(raw: &[u8], dir: &Path, limit: usize) -> Result<Vec<u8>, Rebuild> {
    let mut leaves = Vec::new();
    walk(raw, 0..raw.len(), String::new(), 0, &mut leaves);
    let eol: &[u8] = super::headers::line_end(raw);
    let mut out = Vec::with_capacity(raw.len());
    let mut copied = 0;
    let mut missing = Vec::new();
    for leaf in leaves {
        if !raw[leaf.body.clone()].iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let part_dir = dir.join(&leaf.number);
        let Some(file) = only_file(&part_dir) else {
            if leaf.moved || part_dir.exists() {
                missing.push(leaf.number);
            }
            continue;
        };
        let Ok(length) = std::fs::metadata(&file).map(|m| m.len()) else {
            missing.push(leaf.number);
            continue;
        };
        let room = limit.saturating_sub(out.len() + (leaf.body.start - copied)) as u64;
        if length > limit as u64 || encoded_at_least(length, &leaf.encoding) > room {
            return Err(Rebuild::TooLarge { file, length });
        }
        let bytes = match crate::config::read_capped(&file, limit as u64) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::FileTooLarge => {
                return Err(Rebuild::TooLarge { file, length });
            }
            Err(_) => {
                missing.push(leaf.number);
                continue;
            }
        };
        out.extend_from_slice(&raw[copied..leaf.body.start]);
        out.extend_from_slice(&encode(&bytes, &leaf.encoding, eol));
        copied = leaf.body.end;
        if out.len() > limit {
            return Err(Rebuild::TooLarge {
                file,
                length: bytes.len() as u64,
            });
        }
    }
    if !missing.is_empty() {
        return Err(Rebuild::Missing(missing));
    }
    out.extend_from_slice(&raw[copied..]);
    Ok(out)
}

/// The fewest bytes a file of `length` bytes takes in this transfer encoding. Base64 adds a
/// third; quoted-printable can halve a file of empty CRLF lines; the others keep all but the
/// line breaks at the end.
fn encoded_at_least(length: u64, encoding: &str) -> u64 {
    match encoding {
        "base64" => length.div_ceil(3) * 4,
        "quoted-printable" => length / 2,
        _ => 0,
    }
}

/// The one regular file in a folder, not a link.
fn only_file(dir: &Path) -> Option<std::path::PathBuf> {
    let mut files = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()));
    let first = files.next()?;
    files.next().is_none().then(|| first.path())
}

/// Finds the leaves of the part in `range`, numbered as IMAP does.
fn walk(
    raw: &[u8],
    range: std::ops::Range<usize>,
    number: String,
    depth: usize,
    out: &mut Vec<Leaf>,
) {
    if depth > 32 {
        return;
    }
    let part = &raw[range.clone()];
    let (headers, body_start) = header_block(part);
    let content_type = header(&headers, "content-type").unwrap_or_default();
    let lower = content_type.to_ascii_lowercase();
    let body = range.start + body_start..range.end;
    if lower.trim_start().starts_with("multipart/")
        && let Some(boundary) = parameter(&content_type, "boundary")
    {
        for (i, child) in children(raw, body, boundary.as_bytes())
            .into_iter()
            .enumerate()
        {
            let child_number = if number.is_empty() {
                (i + 1).to_string()
            } else {
                format!("{number}.{}", i + 1)
            };
            walk(raw, child, child_number, depth + 1, out);
        }
        return;
    }
    out.push(Leaf {
        number: if number.is_empty() {
            "1".into()
        } else {
            number
        },
        body,
        encoding: header(&headers, "content-transfer-encoding")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase(),
        moved: header(&headers, "x-apple-content-length").is_some(),
    });
}

/// The unfolded header lines of a part, and where its body starts.
fn header_block(part: &[u8]) -> (Vec<(String, String)>, usize) {
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut at = 0;
    while at < part.len() {
        let end = memchr::memchr(b'\n', &part[at..]).map_or(part.len(), |i| at + i + 1);
        let line = super::headers::trim_line_end(&part[at..end]);
        at = end;
        if line.is_empty() {
            return (headers, at);
        }
        let text = String::from_utf8_lossy(line);
        if matches!(line[0], b' ' | b'\t') {
            if let Some(last) = headers.last_mut() {
                last.1.push(' ');
                last.1.push_str(text.trim());
            }
        } else if let Some((name, value)) = text.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
    }
    (headers, part.len())
}

fn header(headers: &[(String, String)], name: &str) -> Option<String> {
    headers
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.clone())
}

/// A parameter of a header value (`boundary="abc"`).
fn parameter(value: &str, name: &str) -> Option<String> {
    for piece in value.split(';').skip(1) {
        let (key, val) = piece.split_once('=')?;
        if key.trim().eq_ignore_ascii_case(name) {
            let val = val.trim().trim_matches('"');
            return (!val.is_empty()).then(|| val.to_owned());
        }
    }
    None
}

/// The parts of a multipart body: the ranges between `--boundary` lines, each without the
/// line break that belongs to the next boundary line.
fn children(
    raw: &[u8],
    body: std::ops::Range<usize>,
    boundary: &[u8],
) -> Vec<std::ops::Range<usize>> {
    let mut delimiter = b"--".to_vec();
    delimiter.extend_from_slice(boundary);
    let mut parts = Vec::new();
    let mut open: Option<usize> = None;
    let mut at = body.start;
    while at < body.end {
        let end = memchr::memchr(b'\n', &raw[at..body.end]).map_or(body.end, |i| at + i + 1);
        let line = super::headers::trim_line_end(&raw[at..end]);
        if let Some(rest) = line.strip_prefix(delimiter.as_slice()) {
            let rest = rest.trim_ascii();
            if rest.is_empty() || rest == b"--" {
                if let Some(start) = open.take() {
                    // The line break before the boundary line is the boundary's.
                    let mut stop = at;
                    if stop > start && raw[stop - 1] == b'\n' {
                        stop -= 1;
                        if stop > start && raw[stop - 1] == b'\r' {
                            stop -= 1;
                        }
                    }
                    parts.push(start..stop.max(start));
                }
                if rest == b"--" {
                    break;
                }
                open = Some(end);
            }
        }
        at = end;
    }
    parts
}

/// The file's bytes in the part's transfer encoding.
fn encode(bytes: &[u8], encoding: &str, eol: &[u8]) -> Vec<u8> {
    match encoding {
        "base64" => base64(bytes, eol),
        "quoted-printable" => quoted_printable(bytes, eol),
        _ => {
            let mut out = bytes.to_vec();
            while out.last() == Some(&b'\n') || out.last() == Some(&b'\r') {
                out.pop();
            }
            out
        }
    }
}

fn base64(bytes: &[u8], eol: &[u8]) -> Vec<u8> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(bytes.len() * 4 / 3 + bytes.len() / 57 * 2 + 4);
    for (i, chunk) in bytes.chunks(3).enumerate() {
        if i > 0 && i % 19 == 0 {
            out.extend_from_slice(eol);
        }
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(ALPHABET[(n >> 18) as usize & 63]);
        out.push(ALPHABET[(n >> 12) as usize & 63]);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) as usize & 63]
        } else {
            b'='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n as usize & 63]
        } else {
            b'='
        });
    }
    out
}

fn quoted_printable(bytes: &[u8], eol: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() * 3 / 2);
    let mut column = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' || (b == b'\r' && bytes.get(i + 1) == Some(&b'\n')) {
            out.extend_from_slice(eol);
            column = 0;
            i += if b == b'\r' { 2 } else { 1 };
            continue;
        }
        let next_is_break = matches!(bytes.get(i + 1), None | Some(b'\n') | Some(b'\r'));
        let plain = (b'!'..=b'~').contains(&b) && b != b'='
            || (matches!(b, b' ' | b'\t') && !next_is_break);
        let width = if plain { 1 } else { 3 };
        if column + width > 75 {
            out.push(b'=');
            out.extend_from_slice(eol);
            column = 0;
        }
        if plain {
            out.push(b);
        } else {
            out.extend_from_slice(format!("={b:02X}").as_bytes());
        }
        column += width;
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_reads_flags() {
        let message = b"Subject: x\n\nbody\n";
        let mut file = format!("{}\n", message.len()).into_bytes();
        file.extend_from_slice(message);
        file.extend_from_slice(b"<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>flags</key><integer>83</integer></dict></plist>");
        let emlx = split(&file).unwrap();
        assert_eq!(emlx.message, message);
        assert_eq!(
            emlx.flags,
            Some(Flags {
                seen: true,
                starred: true,
                answered: false,
                draft: true
            })
        );
        assert!(emlx.deleted);
        assert!(split(b"99\nshort").is_none());
        assert!(split(b"x\n").is_none());
    }

    #[test]
    fn base64_lines() {
        assert_eq!(base64(b"Man", b"\n"), b"TWFu");
        assert_eq!(base64(b"Ma", b"\n"), b"TWE=");
        assert_eq!(base64(b"M", b"\n"), b"TQ==");
        let long = base64(&[0u8; 60], b"\n");
        assert_eq!(long.iter().position(|b| *b == b'\n'), Some(76));
    }

    #[test]
    fn quoted_printable_breaks_long_lines() {
        let encoded = quoted_printable(&[b'a'; 100], b"\n");
        assert!(encoded.split(|b| *b == b'\n').all(|line| line.len() <= 76));
        assert_eq!(quoted_printable(b"a=b \n", b"\n"), b"a=3Db=20\n");
    }

    #[test]
    fn numbers_parts_as_imap_does() {
        let raw = b"Content-Type: multipart/mixed; boundary=\"o\"\n\n--o\nContent-Type: multipart/alternative; boundary=i\n\n--i\nContent-Type: text/plain\n\nplain\n--i\nContent-Type: text/html\n\n<p>x</p>\n--i--\n--o\nContent-Type: application/pdf\nContent-Transfer-Encoding: base64\nX-Apple-Content-Length: 3\n\n\n--o--\n";
        let mut leaves = Vec::new();
        walk(raw, 0..raw.len(), String::new(), 0, &mut leaves);
        let numbers: Vec<_> = leaves.iter().map(|l| l.number.as_str()).collect();
        assert_eq!(numbers, ["1.1", "1.2", "2"]);
        assert_eq!(&raw[leaves[0].body.clone()], b"plain");
        assert!(leaves[2].body.is_empty() && leaves[2].moved);
    }
}
