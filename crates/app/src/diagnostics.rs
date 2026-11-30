//! What a person attaches to a bug report: the log files and the crash reports, in the profile's
//! logs folder (`hyperbox_core::profile::logs`), without personal data. docs/adr/0018,
//! docs/bug-report.md.

mod crash;
mod logger;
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
    let system = system();
    log::info!("{}", system.trim_end().replace('\n', "; "));
    crash::install_hook(dir.clone(), system);
    crash::note_earlier(&dir);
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
    let install = if crate::install::is_package() {
        "package"
    } else if crate::appimage::AppImage::from_env().is_some() {
        "AppImage"
    } else {
        "source build"
    };
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".into());
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".into());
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

/// `PRETTY_NAME` of os-release.
fn os_name() -> String {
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
