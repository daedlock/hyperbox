use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};

const MAIN_QML: &str = "qrc:/qt/qml/Hyperbox/qml/Main.qml";

/// The version this binary reports: the release's (the release build sets `HYPERBOX_VERSION`),
/// else the workspace manifest's placeholder. Only this file reads the variable: a new version
/// compiles main.rs again and nothing else, so the compile cache serves every crate.
const VERSION: &str = match option_env!("HYPERBOX_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

fn main() {
    // SAFETY: no other thread exists yet.
    unsafe { hyperbox::memory::configure_heap() };
    hyperbox_core::set_version(VERSION);
    // `hyperbox mcp --key <key>`: an agent's MCP on stdio, relayed to the running Hyperbox. It
    // writes nothing to stdout but MCP, so it runs before the log starts.
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        let args: Vec<String> = std::env::args().skip(2).collect();
        std::process::exit(hyperbox::agents::relay(&args));
    }
    // The log (stderr and the profile's log file; RUST_LOG changes the level) and crash reports.
    hyperbox::diagnostics::start();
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
    #[cfg(target_os = "linux")]
    linux_start();
    // SAFETY: no other thread exists yet.
    unsafe {
        hyperbox::configure_rendering();
        hyperbox::webengine::configure_chromium();
        hyperbox::platform::configure_qt(hyperbox::platform::current());
    }
    // Real mail by default; `--demo` shows the demo Accounts (never touching real data).
    let demo = std::env::args().any(|a| a == "--demo");
    // The desktop entry's Compose action, or a `mailto:` link it opens (`%u`), without D-Bus
    // activation.
    let launch = {
        use hyperbox_desktop::application::Launch;
        let args: Vec<String> = std::env::args().skip(1).collect();
        match Launch::of_links(args.iter().map(String::as_str)) {
            Launch::Open if args.iter().any(|a| a == "--compose") => Launch::Compose,
            launch => launch,
        }
    };
    // An AppImage installs its launcher files, and so does a dev profile, with its dev icon.
    #[cfg(target_os = "linux")]
    {
        let data_home = hyperbox::service::data_home();
        if let Some(appimage) = hyperbox::appimage::AppImage::from_env() {
            hyperbox::appimage::integrate(&appimage, &data_home);
        } else {
            hyperbox::dev_launcher::integrate(&data_home);
        }
    }
    let mode = if demo {
        hyperbox::service::Mode::Demo
    } else {
        hyperbox::service::Mode::real(hyperbox_core::profile::home())
    };
    let instance = match &mode {
        hyperbox::service::Mode::Real { data, .. } => {
            match hyperbox::instance::Instance::acquire(data, &launch) {
                Ok(Some(primary)) => Some(primary),
                Ok(None) => return,
                Err(error) => {
                    log::error!("could not open or activate this profile: {error}");
                    std::process::exit(1);
                }
            }
        }
        hyperbox::service::Mode::Demo => None,
    };
    hyperbox::service::set_mode(mode);
    hyperbox::agents::start();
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
    hyperbox::diagnostics::watch_hangs();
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
            #[cfg(target_os = "linux")]
            hyperbox::instance::serve_bus();
            if launch != hyperbox_desktop::application::Launch::Open {
                hyperbox::instance::launch("", &launch);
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

/// The Linux-only steps before Qt: the AppArmor and installer commands, then the sandbox check.
#[cfg(target_os = "linux")]
fn linux_start() {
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
        log::error!("{text}");
        if let Err(e) = hyperbox::notify_once("Hyperbox cannot start its mail reader", &text) {
            log::error!("no notification of the sandbox: {e}");
        }
        std::process::exit(1);
    }
}

/// `--register`: 0 when the launcher files are right, 2 when another install's desktop entry
/// stays, 1 on a failure.
#[cfg(target_os = "linux")]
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
#[cfg(target_os = "linux")]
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
