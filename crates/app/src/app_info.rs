//! `AppInfo`: a QML singleton with facts about the running app.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(QString, version, READ, CONSTANT)]
        /// The dev profile's name (`Devel` in a debug build); "" for the release app.
        #[qproperty(QString, profile, READ, CONSTANT)]
        #[qproperty(
            bool,
            company_logos_available,
            READ,
            CONSTANT,
            cxx_name = "companyLogosAvailable"
        )]
        /// Started with `--background` (start at login): the window loads but does not
        /// show until the user opens Hyperbox.
        #[qproperty(bool, start_hidden, READ, CONSTANT, cxx_name = "startHidden")]
        /// The settings file, for every QtCore `Settings`: in the profile's home folder, so
        /// settings never go to Qt's place for the platform (a registry or a plist).
        #[qproperty(QUrl, settings_file, READ, CONSTANT, cxx_name = "settingsFile")]
        type AppInfo = super::AppInfoRust;
    }
}

use cxx_qt_lib::{QString, QUrl};
use hyperbox_desktop::notifications::BACKGROUND_FLAG;

pub struct AppInfoRust {
    version: QString,
    profile: QString,
    company_logos_available: bool,
    start_hidden: bool,
    settings_file: QUrl,
}

impl Default for AppInfoRust {
    fn default() -> Self {
        Self {
            company_logos_available: crate::sender_photo::logo_dev_token().is_some(),
            version: QString::from(hyperbox_core::version()),
            profile: QString::from(hyperbox_core::profile::NAME),
            start_hidden: std::env::args().any(|a| a == BACKGROUND_FLAG),
            settings_file: QUrl::from_local_file(&QString::from(
                hyperbox_core::profile::settings_file()
                    .to_string_lossy()
                    .as_ref(),
            )),
        }
    }
}
