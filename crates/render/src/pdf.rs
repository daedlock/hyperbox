//! A PDF of mail pages (`cpp/pdfrender.cpp`): each page laid out with litehtml as the reader lays
//! it out, on A4 pages one after another. Runs on any thread; never on the GUI thread, as a long
//! mail takes seconds.

use std::ffi::{c_char, c_int, c_void};
use std::path::Path;

/// One page of the PDF: its HTML (a whole document), whether remote images may load, the bytes of
/// the images it asked for ([`pdf_images`]), by key, and whether it stays on a page with the next
/// part's start. Empty bytes: the image did not load.
pub struct PdfPart<'a> {
    pub html: &'a str,
    pub remote: bool,
    pub images: &'a [(String, Vec<u8>)],
    pub keep: Keep,
}

/// Where a part may end a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    /// The next part may start on a new page.
    Alone,
    /// The part moves to a new page unless the next part's start fits under it (a header).
    WithNext,
}

/// Why the PDF was not written.
#[derive(Debug, PartialEq, Eq)]
pub enum PdfError {
    /// The file could not be opened for writing.
    Open,
    /// A page or the end of the file could not be written.
    Write,
}

#[repr(C)]
struct Image {
    key: *const c_char,
    key_len: usize,
    data: *const c_char,
    data_len: usize,
}

#[repr(C)]
struct Part {
    html: *const c_char,
    html_len: usize,
    remote: bool,
    images: *const Image,
    image_count: usize,
    keep_with_next: bool,
}

const OK: c_int = 0;
const OPEN_FAILED: c_int = 1;

unsafe extern "C" {
    fn hyperbox_render_pdf_images(
        html: *const c_char,
        len: usize,
        remote: bool,
        ctx: *mut c_void,
        found: unsafe extern "C" fn(*mut c_void, *const c_char, usize),
    );
    fn hyperbox_render_pdf(
        parts: *const Part,
        count: usize,
        family: *const c_char,
        family_len: usize,
        pixel_size: c_int,
        out: *const c_char,
        out_len: usize,
    ) -> c_int;
}

unsafe extern "C" fn push_key(ctx: *mut c_void, key: *const c_char, len: usize) {
    // SAFETY: `ctx` is the `Vec` of `pdf_images`, and `key` holds `len` bytes, both for this call.
    let keys = unsafe { &mut *ctx.cast::<Vec<String>>() };
    let bytes = unsafe { std::slice::from_raw_parts(key.cast::<u8>(), len) };
    keys.push(String::from_utf8_lossy(bytes).into_owned());
}

/// The images the page asks for: its `cid:` parts, and its remote images when `remote`.
pub fn pdf_images(html: &str, remote: bool) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    // SAFETY: the pointers live for the call; `push_key` gets `keys` back as its context.
    unsafe {
        hyperbox_render_pdf_images(
            html.as_ptr().cast(),
            html.len(),
            remote,
            (&raw mut keys).cast(),
            push_key,
        );
    }
    keys
}

/// Writes `parts` to `path` in `family` at `pixel_size` (the mail's default font).
pub fn write_pdf(
    parts: &[PdfPart],
    family: &str,
    pixel_size: i32,
    path: &Path,
) -> Result<(), PdfError> {
    let images: Vec<Vec<Image>> = parts
        .iter()
        .map(|part| {
            part.images
                .iter()
                .map(|(key, data)| Image {
                    key: key.as_ptr().cast(),
                    key_len: key.len(),
                    data: data.as_ptr().cast(),
                    data_len: data.len(),
                })
                .collect()
        })
        .collect();
    let raw: Vec<Part> = parts
        .iter()
        .zip(&images)
        .map(|(part, images)| Part {
            html: part.html.as_ptr().cast(),
            html_len: part.html.len(),
            remote: part.remote,
            images: images.as_ptr(),
            image_count: images.len(),
            keep_with_next: part.keep == Keep::WithNext,
        })
        .collect();
    let out = path.to_string_lossy();
    // SAFETY: every pointer borrows `parts`, `images`, `family` or `out`, which outlive the call.
    let result = unsafe {
        hyperbox_render_pdf(
            raw.as_ptr(),
            raw.len(),
            family.as_ptr().cast(),
            family.len(),
            pixel_size,
            out.as_ptr().cast(),
            out.len(),
        )
    };
    match result {
        OK => Ok(()),
        OPEN_FAILED => Err(PdfError::Open),
        _ => Err(PdfError::Write),
    }
}

#[cfg(test)]
mod tests;
