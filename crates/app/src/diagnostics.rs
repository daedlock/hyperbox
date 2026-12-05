//! What a person attaches to a bug report: the log files, the crash reports and the hang
//! reports, in the profile's logs folder (`hyperbox_core::profile::logs`), without personal data.
//! docs/adr/0018, docs/bug-report.md.

mod crash;
mod hang;
mod logger;
mod qt;
pub mod redact;

use std::ffi::{CStr, c_char};

use hyperbox_core::profile;

unsafe extern "C" {
    /// Qt's runtime version (`qtversion.h`, `extern "C"` in a Qt without a namespace).
    fn qVersion() -> *const c_char;
}

/// The app's start: the logger (stderr and the log file), the crash report hook, and a note
/// of the crash reports since the last start. Call it first in `main`.
pub fn start() {
    let dir = profile::logs();
    logger::init(Some(&dir));
    qt::install();
    let system = system();
    log::info!("{}", system.trim_end().replace('\n', "; "));
    crash::install_hook(dir.clone(), system);
    crash::note_earlier(&dir);
}

/// Writes a hang report when the window stops answering. Call after the QGuiApplication exists,
/// from the GUI thread.
pub fn watch_hangs() {
    hang::start(profile::logs(), system());
}

/// The logger on stderr only, for the tool binaries (captures, benchmarks).
pub fn start_stderr() {
    logger::init(None);
}

/// The version and the system, one `name: value` line each, for the log and crash reports.
fn system() -> String {
    let profile = if profile::RELEASE {
        "release"
    } else {
        profile::NAME
    };
    let install = match install() {
        Install::Package => "package",
        Install::AppImage => "AppImage",
        Install::MacApp => "macOS app",
        Install::Source => "source build",
    };
    let (desktop, session) = desktop();
    format!(
        "version: Hyperbox {} ({profile} profile, {install})\n\
         os: {}; {}\n\
         qt: {}\n\
         desktop: {desktop} ({session})\n",
        hyperbox_core::version(),
        os_name(),
        kernel(),
        qt_version(),
    )
}

/// The bug report form on GitHub, with the version, the install type and the system filled in
/// (`.github/ISSUE_TEMPLATE/bug_report.yml`: a field takes the query value of its id).
pub fn report_url() -> String {
    let install = match install() {
        Install::Package => "AUR (hyperbox-bin)",
        Install::AppImage => "AppImage (install script or download)",
        Install::MacApp => "macOS DMG (install script or download)",
        Install::Source => "Source build",
    };
    let (desktop, session) = desktop();
    let mut url =
        url::Url::parse("https://github.com/daedlock/hyperbox/issues/new").expect("a valid URL");
    url.query_pairs_mut()
        .append_pair("template", "bug_report.yml")
        .append_pair("version", hyperbox_core::version())
        .append_pair("install", install)
        .append_pair("system", &format!("{}, {desktop} on {session}", os_name()));
    url.into()
}

/// The logs folder as a person types it (`~/.hyperbox/logs`).
pub fn logs_folder() -> String {
    let logs = profile::logs();
    std::env::home_dir()
        .and_then(|home| {
            logs.strip_prefix(home)
                .ok()
                .map(|rest| format!("~/{}", rest.display()))
        })
        .unwrap_or_else(|| logs.display().to_string())
}

enum Install {
    Package,
    AppImage,
    /// The app bundle of the DMG, with its updater beside the binary.
    MacApp,
    Source,
}

fn install() -> Install {
    if crate::install::is_package() {
        Install::Package
    } else if packaged_app() {
        if cfg!(target_os = "macos") {
            Install::MacApp
        } else {
            Install::AppImage
        }
    } else {
        Install::Source
    }
}

/// The running program came from a release package that updates itself: the AppImage, or on
/// macOS a bundle with the updater next to the binary (`packaging/macos/build.sh`).
#[cfg(target_os = "linux")]
fn packaged_app() -> bool {
    crate::appimage::AppImage::from_env().is_some()
}

#[cfg(not(target_os = "linux"))]
fn packaged_app() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("UpdateMac").is_file()))
        .unwrap_or(false)
}

/// The desktop's name and its session type (`wayland`, `x11`).
fn desktop() -> (String, String) {
    let var = |name| std::env::var(name).unwrap_or_else(|_| "unknown".into());
    (var("XDG_CURRENT_DESKTOP"), var("XDG_SESSION_TYPE"))
}

/// `PRETTY_NAME` of os-release; on macOS the product name and version (`sw_vers`).
fn os_name() -> String {
    if cfg!(target_os = "macos") {
        let version = std::process::Command::new("/usr/bin/sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned());
        return match version {
            Some(version) => format!("macOS {version}"),
            None => "macOS".into(),
        };
    }
    ["/etc/os-release", "/usr/lib/os-release"]
        .iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| {
            text.lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME="))
                .map(|v| v.trim_matches('"').to_owned())
        })
        .unwrap_or_else(|| std::env::consts::OS.into())
}

/// The kernel's name, release and machine, as `uname -srm` prints them.
fn kernel() -> String {
    // SAFETY: `uname` fills the zeroed struct; each field is a NUL-terminated string.
    unsafe {
        let mut name: libc::utsname = std::mem::zeroed();
        if libc::uname(&mut name) != 0 {
            return std::env::consts::ARCH.into();
        }
        let field = |f: &[c_char]| CStr::from_ptr(f.as_ptr()).to_string_lossy().into_owned();
        format!(
            "{} {} {}",
            field(&name.sysname),
            field(&name.release),
            field(&name.machine)
        )
    }
}

fn qt_version() -> String {
    // SAFETY: Qt returns a static NUL-terminated string.
    unsafe { CStr::from_ptr(qVersion()) }
        .to_string_lossy()
        .into_owned()
}
