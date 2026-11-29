#[cxx_qt::bridge]
pub mod ffi {
    unsafe extern "C++" {
        include!("fonts.h");
        /// Adds the bundled fonts to Qt's font database. Call after the QGuiApplication exists.
        fn hyperbox_register_fonts();
    }
}
