use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};

const MAIN_QML: &str = "qrc:/qt/qml/Hyperbox/qml/Main.qml";

fn main() {
    // Engine reports (sync failures, account states) on stderr; RUST_LOG changes the level.
    // Velopack logs each step of its start at info.
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info,velopack=warn"),
    )
    .init();
    // Before anything else (docs/adr/0017): an install hook exits here, and an update that the
    // last run downloaded but did not apply is applied now (the new version then starts). A
    // package install, or a build with HYPERBOX_DISABLE_AUTOUPDATE=1, runs no Velopack code.
    #[cfg(feature = "updater")]
    if !hyperbox::install::autoupdate_disabled() && !hyperbox::install::is_package() {
        hyperbox::updater::startup();
    }
    // A check of the desktop's notifications; it never opens or wakes the running Hyperbox.
    if std::env::args().any(|a| a == "--test-notification") {
        std::process::exit(hyperbox::send_test_notification());
    }
    if std::env::args().any(|a| a == "--apparmor-profile") {
        std::process::exit(print_apparmor_profile());
    }
    // The installer (packaging/install.sh): the AppImage's launcher files, then exit.
    if std::env::args().any(|a| a == "--register") {
        std::process::exit(register());
    }
    // Before any thread exists (it forks), and before Qt WebEngine: Chromium stops the whole app
    // when its sandbox cannot start.
    if let Some(text) = hyperbox::sandbox::check() {
        eprintln!("hyperbox: {text}");
        if let Err(e) = hyperbox::notify_once("Hyperbox cannot start its mail reader", &text) {
            eprintln!("hyperbox: {e}");
        }
        std::process::exit(1);
    }
    // SAFETY: no other thread exists yet.
    unsafe {
        hyperbox::configure_rendering();
        hyperbox::platform::configure_qt(hyperbox::platform::current());
    }
    // Real mail by default; `--demo` shows the demo Accounts (never touching real data).
    let demo = std::env::args().any(|a| a == "--demo");
    // The desktop entry's Compose action without D-Bus activation.
    let compose = std::env::args().any(|a| a == "--compose");
    let data_home = hyperbox::service::data_home();
    // An AppImage installs its launcher files.
    if let Some(appimage) = hyperbox::appimage::AppImage::from_env() {
        hyperbox::appimage::integrate(&appimage, &data_home);
    }
    move_home();
    let mode = if demo {
        hyperbox::service::Mode::Demo
    } else {
        hyperbox::service::Mode::real(hyperbox_core::profile::home())
    };
    let instance = match &mode {
        hyperbox::service::Mode::Real { data, .. } => {
            match hyperbox::instance::Instance::acquire(data, compose) {
                Ok(Some(primary)) => Some(primary),
                Ok(None) => return,
                Err(error) => {
                    eprintln!("hyperbox: could not open or activate this profile: {error}");
                    std::process::exit(1);
                }
            }
        }
        hyperbox::service::Mode::Demo => None,
    };
    hyperbox::service::set_mode(mode);
    let qml_preview = hyperbox::qml_dev::requested();
    if qml_preview {
        hyperbox::qml_dev::enable_debugging();
    }
    hyperbox::init_webengine();
    // Files that Open wrote in an earlier run, before this run opens any.
    hyperbox::attachment_files::clear_opened_files();
    hyperbox::init();
    hyperbox::set_desktop_identity();
    let mut app = QGuiApplication::new();
    hyperbox_ui::register_fonts();
    hyperbox::install_wheel_debug();
    hyperbox::attachment_files::watch_input();
    if let Some(app) = app.as_mut() {
        hyperbox::set_identity(app);
    }
    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        if hyperbox::qml_dev::from_source() {
            hyperbox::qml_dev::load_qml_from_source(engine.as_mut());
        }
        engine.as_mut().load(&QUrl::from(MAIN_QML));
        if let Some(primary) = &instance {
            primary.watch(engine);
            hyperbox::instance::serve_bus();
            if compose {
                hyperbox::instance::launch("", true);
            }
        }
    }
    let code = hyperbox::exec(app, engine);
    if let Some(primary) = &instance {
        primary.stop_accepting();
    }
    #[cfg(feature = "updater")]
    hyperbox::updater::apply_on_quit();
    hyperbox::updates::after_quit();
    std::process::exit(code);
}

/// The files of a build from before the profile's home folder move there, once; also before
/// the demo, so it never makes the home first. A chosen home (`HYPERBOX_HOME`) is not the
/// profile's: nothing moves into it. When the move stops, Hyperbox does not start.
fn move_home() {
    use hyperbox::move_home::{Old, Shared, move_home};
    if std::env::var_os("HYPERBOX_HOME").is_some() {
        return;
    }
    let Some(old) = Old::of_this_profile() else {
        return;
    };
    let home = hyperbox_core::profile::home();
    match move_home(&old, &home, Shared::of_this_profile()) {
        Ok(true) => eprintln!(
            "hyperbox: moved the files of this profile to {}",
            home.display()
        ),
        Ok(false) => {}
        Err(e) => {
            eprintln!("hyperbox: {e}");
            if let Err(e) = hyperbox::notify_once("Hyperbox did not start", &e.to_string()) {
                eprintln!("hyperbox: {e}");
            }
            std::process::exit(1);
        }
    }
}

/// `--register`: 0 when the launcher files are right, 2 when another install's desktop entry
/// stays, 1 on a failure.
fn register() -> i32 {
    use hyperbox::appimage::{AppImage, Integration, integrate};
    let Some(appimage) = AppImage::from_env() else {
        eprintln!("hyperbox: --register works only in the AppImage");
        return 1;
    };
    let data_home = hyperbox::service::data_home();
    match integrate(&appimage, &data_home) {
        Integration::Done => 0,
        Integration::OtherInstall => {
            eprintln!(
                "hyperbox: {} has the desktop entry of another install; it stays",
                data_home.join("applications").display()
            );
            2
        }
        Integration::Failed => 1,
    }
}

/// The AppArmor profile for this AppImage (or this binary), on stdout.
fn print_apparmor_profile() -> i32 {
    let path = std::env::var_os("APPIMAGE")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_exe().ok());
    match path
        .as_deref()
        .and_then(|p| p.to_str())
        .and_then(hyperbox::sandbox::apparmor_profile)
    {
        Some(profile) => {
            print!("{profile}");
            0
        }
        None => {
            eprintln!("hyperbox: move Hyperbox to a path without \" * ? [ ] {{ }} ^ \\ first");
            1
        }
    }
}
