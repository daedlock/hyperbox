//! A logo the person picks: its format and size from its bytes (no Qt; the window reads it on
//! its worker thread). The image host takes PNG, JPEG and GIF up to 1 MB and 2048 px a side.

use hyperbox_signature::MAX_IMAGE_BYTES;

/// A logo file, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked {
    pub bytes: Vec<u8>,
    pub ext: &'static str,
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
}

/// Why a file cannot be a logo, in the words the window shows.
pub fn read(bytes: Vec<u8>) -> Result<Picked, &'static str> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("The logo is too large. Use an image of at most 1 MB.");
    }
    let (ext, mime, size) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("png", "image/png", png_size(&bytes))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        ("gif", "image/gif", gif_size(&bytes))
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        ("jpg", "image/jpeg", jpeg_size(&bytes))
    } else {
        return Err("Use a PNG, JPEG or GIF image for the logo.");
    };
    let (width, height) = size.ok_or("Hyperbox could not read this image.")?;
    if width == 0 || height == 0 {
        return Err("Hyperbox could not read this image.");
    }
    if width > 2048 || height > 2048 {
        return Err("The logo is too large. Use an image of at most 2048 px on each side.");
    }
    Ok(Picked {
        bytes,
        ext,
        mime,
        width,
        height,
    })
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn png_size(b: &[u8]) -> Option<(u32, u32)> {
    (b.get(12..16)? == b"IHDR").then_some(())?;
    Some((be32(b, 16)?, be32(b, 20)?))
}

fn gif_size(b: &[u8]) -> Option<(u32, u32)> {
    let w = u16::from_le_bytes(b.get(6..8)?.try_into().ok()?);
    let h = u16::from_le_bytes(b.get(8..10)?.try_into().ok()?);
    Some((w.into(), h.into()))
}

/// The size in the first start-of-frame segment.
fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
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
        let len = u16::from_be_bytes([b[at + 2], b[at + 3]]) as usize;
        let sof = matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc);
        if sof {
            let h = u16::from_be_bytes(b.get(at + 5..at + 7)?.try_into().ok()?);
            let w = u16::from_be_bytes(b.get(at + 7..at + 9)?.try_into().ok()?);
            return Some((w.into(), h.into()));
        }
        if len < 2 {
            return None;
        }
        at += 2 + len;
    }
    None
}

/// "64 KB", as the logo pane shows a file's size.
pub fn size_text(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend([8, 6, 0, 0, 0]);
        b
    }

    #[test]
    fn reads_the_three_formats() {
        let p = read(png(256, 128)).unwrap();
        assert_eq!((p.ext, p.width, p.height), ("png", 256, 128));
        let mut gif = b"GIF89a".to_vec();
        gif.extend([64, 0, 32, 0]);
        assert_eq!(read(gif).unwrap().width, 64);
        let jpeg = vec![
            0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 0, 48, 0, 96, 3,
        ];
        let p = read(jpeg).unwrap();
        assert_eq!((p.ext, p.width, p.height), ("jpg", 96, 48));
    }

    #[test]
    fn refuses_what_the_host_refuses() {
        assert!(read(b"<svg></svg>".to_vec()).is_err());
        assert!(read(png(4096, 10)).is_err());
        assert!(read(vec![0x89; MAX_IMAGE_BYTES + 1]).is_err());
        assert!(read(b"\x89PNG\r\n\x1a\n".to_vec()).is_err(), "cut short");
        assert!(read(vec![0xff, 0xd8, 0xff]).is_err(), "cut short");
    }

    #[test]
    fn sizes() {
        assert_eq!(size_text(65_000), "64 KB");
        assert_eq!(size_text(10), "10 B");
    }
}
