//! `AppInfo`: a QML singleton with facts about the running app.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(QString, version, READ, CONSTANT)]
        #[qproperty(
            bool,
            company_logos_available,
            READ,
            CONSTANT,
            cxx_name = "companyLogosAvailable"
        )]
        /// Started with `--background` (start at login, HB-136): the window loads but does not
        /// show until the user opens Hyperbox.
        #[qproperty(bool, start_hidden, READ, CONSTANT, cxx_name = "startHidden")]
        type AppInfo = super::AppInfoRust;
    }
}

use cxx_qt_lib::QString;
use hyperbox_desktop::notifications::BACKGROUND_FLAG;

pub struct AppInfoRust {
    version: QString,
    company_logos_available: bool,
    start_hidden: bool,
}

impl Default for AppInfoRust {
    fn default() -> Self {
        Self {
            company_logos_available: crate::sender_photo::logo_dev_token().is_some(),
            version: QString::from(hyperbox_core::VERSION),
            start_hidden: std::env::args().any(|a| a == BACKGROUND_FLAG),
        }
    }
}
