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
}

/// Every mail page gives back what it can without a change on screen (`MailDocument::releaseAll`):
/// decoded images whose textures exist, the parsed documents of pages that do not show, and the
/// pages on the shelf. Call on the GUI thread.
pub fn release_memory() {
    // SAFETY: the caller is on the GUI thread, where the pages live.
    unsafe { hyperbox_render_release_memory() };
}

mod pdf;
pub use pdf::{Keep, PdfError, PdfPart, pdf_images, write_pdf};
