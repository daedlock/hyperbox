#[cxx_qt::bridge]
pub mod ffi {
    unsafe extern "C++" {
        include!("webengine.h");
        /// Sets up Qt WebEngine for Qt Quick. Call before the QGuiApplication exists.
        fn hyperbox_init_webengine();
    }
}
