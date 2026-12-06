//! The C++ side of the macOS platform module (`platform::macos`): the Dock badge (`cpp/dock.mm`)
//! and the menu bar item (`cpp/menubar.mm`). This file is in `src/` and not under `platform/`
//! because the cxx-qt build wants every bridge file of a crate in one folder (QTBUG-93443);
//! `platform/macos.rs` declares it with a `#[path]`.

#[cxx_qt::bridge]
pub mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("dock.h");
        fn hyperbox_app_set_dock_badge(label: &QString);
        fn hyperbox_app_register_with_appkit();
        include!("menubar.h");
        fn hyperbox_app_menubar_start(
            name: &QString,
            title: &QString,
            open: &QString,
            compose: &QString,
            quit: &QString,
            action: fn(u8),
        );
        fn hyperbox_app_menubar_show(
            image: &[u8],
            image2x: &[u8],
            state: &QString,
            description: &QString,
        );
        fn hyperbox_app_menubar_set_visible(visible: bool);
        fn hyperbox_app_quit();
        fn hyperbox_app_cancel_quit();
        fn hyperbox_app_answer_quit();
    }
}
