//! One launcher owns each on-disk mail profile. Take the kernel lock before starting Qt
//! or SQLite. A second launcher can queue activation even while the first loads its UI.
//! On macOS, Launch Services opens a running app's bundle without a new process, and a
//! `mailto:` link comes as a file-open event (`instance.cpp`); the lock and the socket still
//! guard a second start from a terminal.

use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt};
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hyperbox_desktop::application::Launch;

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("instance.h");
        fn hyperbox_app_activate_window(token: &QString);
        fn hyperbox_app_watch_launcher(engine: Pin<&mut QQmlApplicationEngine>, socket: i32);
        fn hyperbox_app_launch(token: &QString, compose: bool, mailto: &QString);
    }
}

/// Shows the window; `Compose` also starts a new message, and `Mailto` one from its link. From
/// any thread.
pub fn launch(token: &str, launch: &Launch) {
    let mailto = match launch {
        Launch::Mailto(fields) => fields.to_json(),
        Launch::Open | Launch::Compose => String::new(),
    };
    ffi::hyperbox_app_launch(
        &cxx_qt_lib::QString::from(token),
        *launch == Launch::Compose,
        &cxx_qt_lib::QString::from(&mailto),
    );
}

/// A link the system opened with this running Hyperbox (macOS: a `mailto:` link through Launch
/// Services, `instance.cpp`). A `mailto:` link starts a new message; another link shows the
/// window.
///
/// # Safety
/// `link` is a valid NUL-terminated string (`instance.cpp` passes a `QByteArray`'s data).
#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hyperbox_app_open_link(link: *const std::ffi::c_char) {
    // SAFETY: the caller promises a valid NUL-terminated string.
    let link = unsafe { std::ffi::CStr::from_ptr(link) }.to_string_lossy();
    launch("", &Launch::of_links([link.as_ref()]));
}

/// Receives launches from the desktop: `org.freedesktop.Application` on the session bus, for the
/// `DBusActivatable` desktop entry (docs/adr/0009). Call once, after the window loaded. It starts
/// when the mail store is open; until then, a launch reaches this process through its socket.
#[cfg(target_os = "linux")]
pub fn serve_bus() {
    use hyperbox_desktop::application::serve;
    crate::service::when_started(|service| {
        service.spawn(async {
            match serve(|request| launch(&request.token, &request.launch)).await {
                Ok(Some(_connection)) => std::future::pending::<()>().await,
                Ok(None) => log::info!("another Hyperbox receives the desktop's launches"),
                Err(e) => log::warn!("no launches from the desktop over D-Bus: {e}"),
            }
        });
    });
}

/// Raises the main window for a desktop notification click. Call on the GUI thread.
pub(crate) fn activate_window(token: &cxx_qt_lib::QString) {
    ffi::hyperbox_app_activate_window(token);
}

/// A launch for the owner's socket, before the activation token (empty without one):
/// `compose\n` for a new message, `mailto\n` and the link's fields as one JSON line for a
/// `mailto:` link (at most about 33 KiB: a link is at most `MAX_LINK` bytes, and JSON at most
/// doubles it), nothing to show the window (`instance.cpp` reads it).
fn payload(launch: &Launch) -> Vec<u8> {
    match launch {
        Launch::Open => Vec::new(),
        Launch::Compose => b"compose\n".to_vec(),
        Launch::Mailto(fields) => format!("mailto\n{}\n", fields.to_json()).into_bytes(),
    }
}

/// The launcher socket's path. Unix socket paths are short (108 bytes on Linux, 104 on macOS).
/// Linux addresses the already-open directory by its fd, so long XDG paths, symlinks and
/// alternative spellings lead to the same endpoint; macOS has no `/proc`, and the profile's home
/// folder (`~/.hyperbox`) is short.
#[cfg(target_os = "linux")]
fn endpoint(directory: &File, _data: &Path) -> PathBuf {
    PathBuf::from(format!(
        "/proc/self/fd/{}/launcher.sock",
        directory.as_raw_fd()
    ))
}

#[cfg(not(target_os = "linux"))]
fn endpoint(_directory: &File, data: &Path) -> PathBuf {
    data.join("launcher.sock")
}

pub struct Instance {
    // Keep the locked directory open until the window, engine, and IPC endpoint are gone.
    _directory: File,
    socket: UnixDatagram,
    endpoint: PathBuf,
}

impl Instance {
    /// Returns None once the owner has an activation request in its socket buffer.
    /// `launch`: what this start asks for (`--compose`, a `mailto:` link).
    pub fn acquire(data: &Path, launch: &Launch) -> io::Result<Option<Self>> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(data)?;
        let directory = File::open(data)?;
        let endpoint = endpoint(&directory, data);
        let deadline = Instant::now() + Duration::from_secs(3);
        let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
        let sender = UnixDatagram::unbound()?;
        sender.set_nonblocking(true)?;
        loop {
            match directory.try_lock() {
                Ok(()) => {
                    // A process that was killed leaves its socket name, but loses its lock.
                    match fs::symlink_metadata(&endpoint) {
                        Ok(meta) if meta.file_type().is_socket() => fs::remove_file(&endpoint)?,
                        Ok(_) => return Err(io::Error::other("launcher.sock is not a socket")),
                        Err(e) if e.kind() == ErrorKind::NotFound => {}
                        Err(e) => return Err(e),
                    }
                    let socket = UnixDatagram::bind(&endpoint)?;
                    fs::set_permissions(&endpoint, fs::Permissions::from_mode(0o600))?;
                    return Ok(Some(Self {
                        _directory: directory,
                        socket,
                        endpoint,
                    }));
                }
                Err(fs::TryLockError::Error(e)) => return Err(e),
                Err(fs::TryLockError::WouldBlock) => {}
            }
            let mut payload = payload(launch);
            if token.len() <= 4096 {
                payload.extend_from_slice(token.as_bytes());
            }
            match sender.send_to(&payload, &endpoint) {
                Ok(_) => return Ok(None),
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::NotFound | ErrorKind::ConnectionRefused | ErrorKind::WouldBlock
                    ) && Instant::now() < deadline =>
                {
                    // The owner is binding, exiting, or draining an earlier burst. Retry the lock
                    // as well as the send, so a launcher can take over after an interrupted start.
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Dispatch queued launches on Qt's event loop, to this engine's main window.
    pub fn watch(&self, engine: std::pin::Pin<&mut cxx_qt_lib::QQmlApplicationEngine>) {
        ffi::hyperbox_app_watch_launcher(engine, self.socket.as_raw_fd());
    }

    /// Stop accepting launches after the windows close. The lock stays held until process exit,
    /// alongside the mail service and its SQLite connections.
    pub fn stop_accepting(&self) {
        if let Err(e) = fs::remove_file(&self.endpoint) {
            log::warn!("could not remove the launcher socket: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_desktop::mailto::{MAX_LINK, Mailto};

    /// A second start with a link hands it to the owner through the socket, and makes no window.
    #[test]
    fn a_second_start_hands_its_mailto_link_to_the_owner() {
        let dir = tempfile::tempdir().unwrap();
        let owner = Instance::acquire(dir.path(), &Launch::Open)
            .unwrap()
            .expect("the first start owns the profile");
        let link = Mailto::parse("mailto:sam@example.com?subject=Plans&body=See%0Ayou").unwrap();
        let second = Instance::acquire(dir.path(), &Launch::Mailto(link.clone())).unwrap();
        assert!(second.is_none(), "the owner got it");
        let mut buffer = vec![0; 64 * 1024];
        let n = owner.socket.recv(&mut buffer).unwrap();
        let sent = String::from_utf8(buffer[..n].to_vec()).unwrap();
        let rest = sent.strip_prefix("mailto\n").unwrap();
        let (json, _token) = rest.split_once('\n').unwrap();
        assert_eq!(json, link.to_json());
        let fields: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(fields["body"], "See\nyou");
    }

    /// The longest link fits the owner's buffer (`instance.cpp`: 64 KiB with the token).
    #[test]
    fn the_longest_link_fits_one_datagram() {
        // A raw quote is one byte of the link and two of JSON: the most it grows.
        let quotes = "\"".repeat(MAX_LINK - 40);
        let link = Mailto::parse(&format!("mailto:a@example.com?body={quotes}")).unwrap();
        let size = payload(&Launch::Mailto(link)).len();
        assert!(size + 4096 <= 64 * 1024, "{size}");
        assert_eq!(payload(&Launch::Compose), b"compose\n");
        assert!(payload(&Launch::Open).is_empty());
    }
}
