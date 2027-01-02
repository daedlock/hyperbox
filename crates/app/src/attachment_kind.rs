//! What an attachment is, for its tile and the previewer (attachments.md): the kind its
//! name and MIME type declare, checked against its first bytes, and the size of an image read
//! from its header. Nothing here decodes a whole file.

use serde::Serialize;

/// How the previewer shows a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Image,
    Pdf,
    /// Prose: Geist at the 60ch measure.
    Text,
    /// Code and data: Geist Mono, no wrap.
    Code,
    Audio,
    Video,
    /// An attached message (`.eml`, `message/rfc822`).
    Mail,
    /// A binary file that can run a program: a card with Save only.
    Program,
    /// Anything Hyperbox cannot preview: the honest card.
    Other,
}

/// What a fetched file holds, for QML.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Info {
    pub kind: Kind,
    /// The bytes do not match the declared kind (S10).
    pub damaged: bool,
    /// "JPEG", "PNG", "PDF"…: the header's meta.
    pub format: String,
    /// Image pixels, from the header; 0 when unknown.
    pub width: u32,
    pub height: u32,
}

const IMAGE: [&str; 13] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "heic", "heif", "avif", "jfif", "tif",
    "tiff",
];
const PROSE: [&str; 4] = ["txt", "text", "md", "markdown"];
const CODE: [&str; 52] = [
    "csv",
    "tsv",
    "log",
    "json",
    "xml",
    "yaml",
    "yml",
    "ics",
    "vcf",
    "html",
    "htm",
    "xhtml",
    "css",
    "rs",
    "c",
    "h",
    "cc",
    "cpp",
    "hpp",
    "py",
    "sh",
    "bash",
    "zsh",
    "fish",
    "csh",
    "ksh",
    "js",
    "mjs",
    "ts",
    "tsx",
    "jsx",
    "toml",
    "ini",
    "conf",
    "cfg",
    "go",
    "java",
    "kt",
    "rb",
    "php",
    "lua",
    "pl",
    "sql",
    "desktop",
    "diff",
    "patch",
    "bat",
    "cmd",
    "ps1",
    "vbs",
    "jnlp",
    "flatpakref",
];
const AUDIO: [&str; 9] = [
    "mp3", "ogg", "oga", "opus", "flac", "wav", "m4a", "aac", "weba",
];
const VIDEO: [&str; 7] = ["mp4", "m4v", "webm", "mkv", "mov", "ogv", "avi"];

fn extension(name: &str) -> String {
    let name = name.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    name.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

/// The kind a file's name and MIME type declare.
pub fn declared(name: &str, mime_type: &str) -> Kind {
    let ext = extension(name);
    let mime = mime_type.to_ascii_lowercase();
    let ext = ext.as_str();
    if crate::attachment_files::runs_code(name) && !CODE.contains(&ext) {
        Kind::Program
    } else if ext == "pdf" || mime == "application/pdf" {
        Kind::Pdf
    } else if IMAGE.contains(&ext) || (ext.is_empty() && mime.starts_with("image/")) {
        Kind::Image
    } else if ext == "eml" || mime == "message/rfc822" {
        Kind::Mail
    } else if PROSE.contains(&ext) || (ext.is_empty() && mime == "text/plain") {
        Kind::Text
    } else if CODE.contains(&ext) || (ext.is_empty() && mime.starts_with("text/")) {
        Kind::Code
    } else if AUDIO.contains(&ext) || (ext.is_empty() && mime.starts_with("audio/")) {
        Kind::Audio
    } else if VIDEO.contains(&ext) || (ext.is_empty() && mime.starts_with("video/")) {
        Kind::Video
    } else {
        Kind::Other
    }
}

/// The declared kind checked against the bytes: a file that says it is an image or a PDF must
/// start like one, and a text file must not hold NUL bytes.
pub fn inspect(name: &str, mime_type: &str, bytes: &[u8]) -> Info {
    let kind = declared(name, mime_type);
    let mut info = Info {
        kind,
        damaged: false,
        format: extension(name).to_ascii_uppercase(),
        width: 0,
        height: 0,
    };
    match kind {
        Kind::Image => match image_size(bytes) {
            Some((format, width, height)) => {
                info.format = format.into();
                info.width = width;
                info.height = height;
            }
            None if is_svg(bytes) => info.format = "SVG".into(),
            None => info.damaged = true,
        },
        Kind::Pdf => {
            info.format = "PDF".into();
            info.damaged = !bytes[..bytes.len().min(1024)]
                .windows(5)
                .any(|w| w == b"%PDF-");
        }
        Kind::Text | Kind::Code | Kind::Mail => {
            info.damaged = bytes[..bytes.len().min(8192)].contains(&0);
        }
        _ => {}
    }
    info
}

fn is_svg(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]).to_ascii_lowercase();
    head.trim_start().starts_with('<') && head.contains("<svg")
}

fn be16(b: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?) as u32)
}
fn le16(b: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as u32)
}
fn le24(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at + 3)?;
    Some(s[0] as u32 | (s[1] as u32) << 8 | (s[2] as u32) << 16)
}
fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn le32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The size of the picture in a HEIC or AVIF: the largest of its `ispe` properties, as the tiles
/// of a photo have one of their own.
fn heif_size(b: &[u8]) -> Option<(u32, u32)> {
    let sizes = b
        .windows(4)
        .enumerate()
        .filter(|(_, name)| *name == b"ispe");
    // After the name: the version and flags, then the width and the height.
    let sizes = sizes.filter_map(|(at, _)| Some((be32(b, at + 8)?, be32(b, at + 12)?)));
    sizes.max_by_key(|(width, height)| u64::from(*width) * u64::from(*height))
}

/// The size of the first picture in a TIFF, from its directory.
fn tiff_size(b: &[u8]) -> Option<(u32, u32)> {
    let little = b.starts_with(b"II");
    let short = |at| if little { le16(b, at) } else { be16(b, at) };
    let long = |at| if little { le32(b, at) } else { be32(b, at) };
    let directory = long(4)? as usize;
    let value = |tag| {
        let mut entries = (0..short(directory)? as usize).map(|n| directory + 2 + 12 * n);
        let entry = entries.find(|at| short(*at) == Some(tag))?;
        // A number of 16 bits (type 3) or of 32.
        if short(entry + 2)? == 3 {
            short(entry + 8)
        } else {
            long(entry + 8)
        }
    };
    Some((value(256)?, value(257)?))
}

/// The format and pixel size of a PNG, JPEG, GIF, WebP, BMP, HEIC, AVIF or TIFF, from its header
/// only.
pub fn image_size(b: &[u8]) -> Option<(&'static str, u32, u32)> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(("PNG", be32(b, 16)?, be32(b, 20)?));
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        return Some(("GIF", le16(b, 6)?, le16(b, 8)?));
    }
    if b.starts_with(b"BM") {
        let h = le32(b, 22)? as i32;
        return Some(("BMP", le32(b, 18)?, h.unsigned_abs()));
    }
    if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        return match b.get(12..16)? {
            b"VP8 " => Some(("WebP", le16(b, 26)? & 0x3fff, le16(b, 28)? & 0x3fff)),
            b"VP8L" => {
                let bits = le32(b, 21)?;
                Some(("WebP", (bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
            }
            b"VP8X" => Some(("WebP", le24(b, 24)? + 1, le24(b, 27)? + 1)),
            _ => None,
        };
    }
    if b.get(4..8) == Some(b"ftyp") {
        let format = match b.get(8..12)? {
            b"avif" | b"avis" => "AVIF",
            b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" | b"mif1" | b"msf1" => "HEIC",
            _ => return None,
        };
        // The properties are before the picture itself.
        let (width, height) = heif_size(&b[..b.len().min(1024 * 1024)])?;
        return Some((format, width, height));
    }
    if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        let (width, height) = tiff_size(b)?;
        return Some(("TIFF", width, height));
    }
    if b.starts_with(b"\xff\xd8") {
        // Walk the segments to the first start-of-frame marker.
        let mut at = 2;
        while at + 4 <= b.len() {
            if b[at] != 0xff {
                return None;
            }
            let marker = b[at + 1];
            if marker == 0xff {
                at += 1;
                continue;
            }
            let len = be16(b, at + 2)? as usize;
            let sof = matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc);
            if sof {
                return Some(("JPEG", be16(b, at + 7)?, be16(b, at + 5)?));
            }
            at += 2 + len;
        }
        return None;
    }
    None
}

/// Text shown in the previewer: at most this many bytes (S8).
pub const TEXT_LIMIT: usize = 1024 * 1024;

/// The text of a file, at most [`TEXT_LIMIT`] bytes of it, and whether it was cut. UTF-8 when it
/// is valid, else Windows-1252 (which every byte decodes in), as mail clients guess.
pub fn text(bytes: &[u8]) -> (String, bool) {
    let cut = bytes.len() > TEXT_LIMIT;
    let mut slice = &bytes[..bytes.len().min(TEXT_LIMIT)];
    let bom = slice.starts_with(b"\xef\xbb\xbf");
    if bom {
        slice = &slice[3..];
    }
    let text = match std::str::from_utf8(slice) {
        Ok(s) => s.to_owned(),
        // A cut can split the last character.
        Err(e) if cut && e.error_len().is_none() => {
            String::from_utf8_lossy(&slice[..e.valid_up_to()]).into_owned()
        }
        Err(_) if bom => String::from_utf8_lossy(slice).into_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(slice).0.into_owned(),
    };
    (text.replace("\r\n", "\n"), cut)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_types_declare_a_kind() {
        assert_eq!(
            declared("itinerary.pdf", "application/octet-stream"),
            Kind::Pdf
        );
        assert_eq!(declared("photo.JPG", ""), Kind::Image);
        assert_eq!(declared("scan", "image/png"), Kind::Image);
        assert_eq!(declared("notes.txt", "text/plain"), Kind::Text);
        assert_eq!(declared("main.rs", "text/x-rust"), Kind::Code);
        assert_eq!(declared("page.html", "text/html"), Kind::Code);
        assert_eq!(declared("run.sh", "application/x-sh"), Kind::Code);
        assert_eq!(declared("evil.desktop", ""), Kind::Code);
        assert_eq!(declared("setup.exe", ""), Kind::Program);
        assert_eq!(declared("app.AppImage", ""), Kind::Program);
        assert_eq!(declared("song.mp3", "audio/mpeg"), Kind::Audio);
        assert_eq!(declared("clip.webm", ""), Kind::Video);
        assert_eq!(declared("fwd.eml", ""), Kind::Mail);
        assert_eq!(declared("attached", "message/rfc822"), Kind::Mail);
        assert_eq!(declared("contract.docx", ""), Kind::Other);
        assert_eq!(declared("README", "application/octet-stream"), Kind::Other);
    }

    #[test]
    fn image_headers_give_their_size() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(4032u32.to_be_bytes());
        png.extend(3024u32.to_be_bytes());
        assert_eq!(image_size(&png), Some(("PNG", 4032, 3024)));
        let gif = b"GIF89a\x10\x00\x20\x00";
        assert_eq!(image_size(gif), Some(("GIF", 16, 32)));
        // JPEG: SOI, an APP0 segment, then SOF0 with 600 × 400.
        let jpeg = [
            0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0x00, 0x00, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x01,
            0x90, 0x02, 0x58,
        ];
        assert_eq!(image_size(&jpeg), Some(("JPEG", 600, 400)));
        // Cut or broken headers give nothing, never a panic.
        for n in 0..jpeg.len() {
            assert_eq!(image_size(&jpeg[..n]), None);
        }
        for n in 0..png.len() {
            let _ = image_size(&png[..n]);
        }
        assert_eq!(image_size(b"\xff\xd8\x00\x00\x00\x00"), None);
        assert_eq!(image_size(b"RIFF\0\0\0\0WEBPVP8X"), None);
    }

    #[test]
    fn a_heic_an_avif_and_a_tiff_are_no_damaged_files() {
        let heic = include_bytes!("../tests/fixtures/pictures/corners.heic").as_slice();
        let avif = include_bytes!("../tests/fixtures/pictures/corners.avif").as_slice();
        // The size as numbers of 16 bits, and below in the other order of bytes and of 32 bits.
        let tiff = b"II*\0\x08\0\0\0\x02\0\
            \x00\x01\x03\0\x01\0\0\0\xf0\0\0\0\
            \x01\x01\x03\0\x01\0\0\0\xa0\0\0\0";
        for (name, bytes, format) in [
            ("IMG_0413.HEIC", heic, "HEIC"),
            ("photo.avif", avif, "AVIF"),
            ("scan.tiff", tiff.as_slice(), "TIFF"),
        ] {
            let info = inspect(name, "", bytes);
            assert_eq!(
                (info.kind, info.damaged, info.format.as_str()),
                (Kind::Image, false, format)
            );
            assert_eq!((info.width, info.height), (240, 160), "{name}");
            // Cut or broken headers never panic.
            for n in 0..bytes.len().min(600) {
                let _ = image_size(&bytes[..n]);
                let mut broken = bytes.to_vec();
                broken[n] ^= 0xff;
                let _ = image_size(&broken);
            }
        }
        let mut tiff = b"MM\0*\0\0\0\x08\0\x02".to_vec();
        for (tag, size) in [(256u16, 4032u32), (257, 3024)] {
            tiff.extend(tag.to_be_bytes());
            tiff.extend([0, 4, 0, 0, 0, 1]);
            tiff.extend(size.to_be_bytes());
        }
        assert_eq!(image_size(&tiff), Some(("TIFF", 4032, 3024)));
        // A video has the same first box.
        assert!(inspect("clip.heic", "", b"\0\0\0\x18ftypmp42\0\0\0\0").damaged);
    }

    #[test]
    fn files_that_lie_about_their_type_are_damaged() {
        assert!(inspect("photo.jpg", "image/jpeg", b"not an image").damaged);
        assert!(inspect("doc.pdf", "", b"PK\x03\x04").damaged);
        assert!(!inspect("doc.pdf", "", b"%PDF-1.7\n").damaged);
        assert!(inspect("notes.txt", "", b"ab\0cd").damaged);
        assert!(!inspect("notes.txt", "", "café".as_bytes()).damaged);
        let svg = inspect("logo.svg", "", b"<?xml version=\"1.0\"?><svg></svg>");
        assert_eq!(
            (svg.kind, svg.damaged, svg.format.as_str()),
            (Kind::Image, false, "SVG")
        );
        // Unknown kinds are never damaged: the honest card shows.
        assert!(!inspect("a.docx", "", b"\0\0").damaged);
    }

    #[test]
    fn text_is_utf8_or_windows_1252_and_cut_at_the_limit() {
        assert_eq!(text("a\r\nb".as_bytes()), ("a\nb".into(), false));
        assert_eq!(text(b"\xef\xbb\xbfhi"), ("hi".into(), false));
        assert_eq!(text(b"caf\xe9"), ("café".into(), false));
        let mut big = "é".repeat(TEXT_LIMIT / 2).into_bytes();
        big.insert(0, b'x');
        let (t, cut) = text(&big);
        assert!(
            cut && t.starts_with('x') && t.len() < TEXT_LIMIT,
            "{}",
            t.len()
        );
        assert!(!t.contains('\u{fffd}'));
    }
}
