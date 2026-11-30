//! One launcher owns each on-disk mail profile. Take the kernel lock before starting Qt
//! or SQLite. A second launcher can queue activation even while the first loads its UI.

use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt};
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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
        fn hyperbox_app_launch(token: &QString, compose: bool);
    }
}

/// Shows the window, and for `compose` starts a new message. From any thread.
pub fn launch(token: &str, compose: bool) {
    ffi::hyperbox_app_launch(&cxx_qt_lib::QString::from(token), compose);
}

/// Receives launches from the desktop: `org.freedesktop.Application` on the session bus, for the
/// `DBusActivatable` desktop entry (docs/adr/0009). Call once, after the window loaded. It starts
/// when the mail store is open; until then, a launch reaches this process through its socket.
pub fn serve_bus() {
    use hyperbox_desktop::application::{Launch, serve};
    crate::service::when_started(|service| {
        service.spawn(async {
            match serve(|request| launch(&request.token, request.launch == Launch::Compose)).await {
                Ok(Some(_connection)) => std::future::pending::<()>().await,
                Ok(None) => eprintln!("hyperbox: another Hyperbox receives the desktop's launches"),
                Err(e) => eprintln!("hyperbox: no launches from the desktop over D-Bus: {e}"),
            }
        });
    });
}

/// Raises the main window for a desktop notification click. Call on the GUI thread.
pub(crate) fn activate_window(token: &cxx_qt_lib::QString) {
    ffi::hyperbox_app_activate_window(token);
}

pub struct Instance {
    // Keep the locked directory open until the window, engine, and IPC endpoint are gone.
    _directory: File,
    socket: UnixDatagram,
    endpoint: PathBuf,
}

impl Instance {
    /// Returns None once the owner has an activation request in its socket buffer.
    /// `compose`: the launch asks for a new message (`--compose`).
    pub fn acquire(data: &Path, compose: bool) -> io::Result<Option<Self>> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(data)?;
        let directory = File::open(data)?;
        // Linux socket paths are short. Address the already-open directory by its fd, so
        // long XDG paths, symlinks and alternative spellings lead to the same endpoint.
        let endpoint = PathBuf::from(format!(
            "/proc/self/fd/{}/launcher.sock",
            directory.as_raw_fd()
        ));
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
            // The token alone (empty without one), after "compose\n" for a new message.
            let mut payload = if compose {
                b"compose\n".to_vec()
            } else {
                Vec::new()
            };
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
            eprintln!("hyperbox: could not remove the launcher socket: {e}");
        }
    }
}
