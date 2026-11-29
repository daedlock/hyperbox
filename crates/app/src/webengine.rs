//! Qt WebEngine set-up for the reader's HTML mail (docs/adr/0007).

#[cxx_qt::bridge]
pub mod ffi {
    unsafe extern "C++" {
        include!("webengine.h");
        /// Sets up Qt WebEngine for Qt Quick. Call before the QGuiApplication exists.
        fn hyperbox_app_init_webengine();
    }
}
