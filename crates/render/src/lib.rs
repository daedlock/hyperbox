//! The mail renderer QML module, `Hyperbox.Render` (docs/adr/0022): `MailDocument`, a Qt Quick
//! item that lays a mail out with litehtml (vendored in `third_party/litehtml`) in a worker
//! thread and draws it as scene graph nodes. The engine, its container and its patches live here,
//! apart from the UI kit, so they build, test and change on their own.

/// Registers `Hyperbox.Render` with Qt. Call once, before a QML engine loads anything.
pub fn init() {
    cxx_qt::init_crate!(hyperbox_render);
    cxx_qt::init_qml_module!("Hyperbox.Render");
}
