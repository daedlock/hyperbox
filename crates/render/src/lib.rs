//! The mail renderer QML module, `Hyperbox.Render` (docs/adr/0022): `MailDocument`, a Qt Quick
//! item that lays a mail out with litehtml (vendored in `third_party/litehtml`) in a worker
//! thread and draws it as scene graph nodes. The engine, its container and its patches live here,
//! apart from the UI kit, so they build, test and change on their own.

/// Registers `Hyperbox.Render` with Qt. Call once, before a QML engine loads anything.
pub fn init() {
    cxx_qt::init_crate!(hyperbox_render);
    cxx_qt::init_qml_module!("Hyperbox.Render");
}

unsafe extern "C" {
    fn hyperbox_render_release_memory();
    fn hyperbox_render_html_to_pdf(
        html_utf8: *const std::ffi::c_char,
        html_len: usize,
        out_utf8: *const std::ffi::c_char,
        out_len: usize,
        err_buf: *mut std::ffi::c_char,
        err_cap: usize,
    ) -> bool;
}

/// Every mail page gives back what it can without a change on screen (`MailDocument::releaseAll`):
/// decoded images whose textures exist, the parsed documents of pages that do not show, and the
/// pages on the shelf. Call on the GUI thread.
pub fn release_memory() {
    // SAFETY: the caller is on the GUI thread, where the pages live.
    unsafe { hyperbox_render_release_memory() };
}

/// Lays out `html` with litehtml and paints it directly onto a paginated A4 PDF at `output_path`.
/// Call on the GUI thread.
pub fn render_html_to_pdf(html: &str, output_path: &str) -> Result<(), String> {
    let mut err_buf = [0u8; 256];
    let ok = unsafe {
        hyperbox_render_html_to_pdf(
            html.as_ptr().cast(),
            html.len(),
            output_path.as_ptr().cast(),
            output_path.len(),
            err_buf.as_mut_ptr().cast(),
            err_buf.len(),
        )
    };
    if ok {
        Ok(())
    } else {
        let len = err_buf
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(err_buf.len());
        let msg = String::from_utf8_lossy(&err_buf[..len]).into_owned();
        Err(if msg.is_empty() {
            "Could not render PDF.".into()
        } else {
            msg
        })
    }
}
