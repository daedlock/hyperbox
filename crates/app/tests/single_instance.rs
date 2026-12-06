//! Launch the installed entry point on a private X server with an empty offline mail store.
//! X11 and Xvfb: Linux only.
#![cfg(target_os = "linux")]
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use x11rb::CURRENT_TIME;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, InputFocus, MapState,
};
use x11rb::rust_connection::RustConnection;

// Reap just the processes this test started, including on a failed check.
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for<T>(reason: &str, mut poll: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(value) = poll() {
            return value;
        }
        assert!(Instant::now() < deadline, "timed out: {reason}");
        sleep(Duration::from_millis(20));
    }
}

fn visible_window(x: &RustConnection, root: u32, pid: u32) -> Option<u32> {
    let property = x
        .intern_atom(false, b"_NET_WM_PID")
        .unwrap()
        .reply()
        .unwrap()
        .atom;
    for child in x.query_tree(root).unwrap().reply().unwrap().children {
        let reply = x
            .get_property(false, child, property, AtomEnum::CARDINAL, 0, 1)
            .unwrap()
            .reply()
            .ok()?;
        if reply.value32().and_then(|mut values| values.next()) == Some(pid)
            && x.get_window_attributes(child)
                .unwrap()
                .reply()
                .ok()?
                .map_state
                == MapState::VIEWABLE
        {
            return Some(child);
        }
    }
    None
}

#[test]
fn simultaneous_launches_activate_one_engine_and_allow_restart() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("profile".repeat(18)); // longer than a Unix socket address
    fs::create_dir(&data).unwrap();
    let alias = temp.path().join("same-profile");
    symlink(&data, &alias).unwrap();

    let mut server = Process(
        Command::new("Xvfb")
            .args([
                "-displayfd",
                "1",
                "-screen",
                "0",
                "1280x800x24",
                "-nolisten",
                "tcp",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .expect("Xvfb"),
    );
    let mut number = String::new();
    BufReader::new(server.0.stdout.take().unwrap())
        .read_line(&mut number)
        .unwrap();
    let display = format!(":{}", number.trim());
    let (x, screen) = x11rb::connect(Some(&display)).unwrap();
    let root = x.setup().roots[screen].root;

    // Each launch logs to its own file, so a failed check can show why that launch ended.
    let log = |name: &str| temp.path().join(format!("{name}.log"));
    let output = |name: &str| fs::read_to_string(log(name)).unwrap_or_default();
    let launch = |folder: &Path, platform: &str, name: &str| {
        Process(
            Command::new(env!("CARGO_BIN_EXE_hyperbox"))
                .env("DISPLAY", &display)
                .env("QT_QPA_PLATFORM", platform)
                .env("QT_QUICK_BACKEND", "software")
                .env("HOME", temp.path())
                .env("XDG_RUNTIME_DIR", temp.path())
                .env(
                    "DBUS_SESSION_BUS_ADDRESS",
                    format!("unix:path={}/no-bus", temp.path().display()),
                )
                .env("XDG_CONFIG_HOME", temp.path().join("config"))
                .env("XDG_DATA_HOME", temp.path().join("data"))
                .env("XDG_CACHE_HOME", temp.path().join("cache"))
                .env("HYPERBOX_DATA_DIR", folder)
                .env("HYPERBOX_OFFLINE", "1")
                .env_remove("XDG_ACTIVATION_TOKEN")
                .stderr(fs::File::create(log(name)).unwrap())
                .spawn()
                .unwrap(),
        )
    };
    let mut a = launch(&data, "xcb", "a");
    let mut b = launch(&alias, "xcb", "b");
    let first_won = wait_for("one of the racing launches exits", || {
        if let Some(status) = b.0.try_wait().unwrap() {
            assert!(status.success(), "launch b: {status}\n{}", output("b"));
            return Some(true);
        }
        a.0.try_wait().unwrap().map(|status| {
            assert!(status.success(), "launch a: {status}\n{}", output("a"));
            false
        })
    });
    let (owner, name) = if first_won {
        (&mut a, "a")
    } else {
        (&mut b, "b")
    };
    let window = wait_for("the owner's main window is mapped", || {
        visible_window(&x, root, owner.0.id())
    });
    // The surviving process owns actual SQLite connections for this profile.
    let db = data.join("mail.sqlite");
    assert!(
        fs::read_dir(format!("/proc/{}/fd", owner.0.id()))
            .unwrap()
            .flatten()
            .any(|fd| fs::read_link(fd.path()).ok().as_ref() == Some(&db))
    );

    // The losing launch also activates the window, and that can come after the window shows.
    // Wait for it: otherwise the focus check below can see this activation, not the next
    // launch's, and the window that the test closes opens again for that launch.
    wait_for("the losing launch focuses the window", || {
        (x.get_input_focus().unwrap().reply().unwrap().focus == window).then_some(())
    });
    // Move the focus away. A second launcher without a usable Qt backend can only succeed if
    // it forwards before GUI initialization. The existing window must get the focus again.
    x.set_input_focus(InputFocus::PARENT, root, CURRENT_TIME)
        .unwrap()
        .check()
        .unwrap();
    assert_eq!(x.get_input_focus().unwrap().reply().unwrap().focus, root);
    let mut forwarded = launch(&alias, "no-such-platform", "forwarded");
    let status = wait_for("the second launch returns", || {
        forwarded.0.try_wait().unwrap()
    });
    assert!(status.success(), "{status}\n{}", output("forwarded"));
    wait_for("the same window regains the focus", || {
        (x.get_input_focus().unwrap().reply().unwrap().focus == window).then_some(())
    });

    let atom = |name: &[u8]| x.intern_atom(false, name).unwrap().reply().unwrap().atom;
    let close = ClientMessageEvent::new(
        32,
        window,
        atom(b"WM_PROTOCOLS"),
        [atom(b"WM_DELETE_WINDOW"), CURRENT_TIME, 0, 0, 0],
    );
    x.send_event(false, window, EventMask::NO_EVENT, close)
        .unwrap()
        .check()
        .unwrap();
    let status = wait_for("closing the last window exits", || {
        owner.0.try_wait().unwrap()
    });
    assert!(status.success(), "{status}\n{}", output(name));
    assert!(!data.join("launcher.sock").exists());

    let mut restart = launch(&data, "xcb", "restart");
    wait_for("restart after clean exit", || {
        visible_window(&x, root, restart.0.id())
    });
    restart.0.kill().unwrap();
    restart.0.wait().unwrap();
    let recovery = launch(&data, "xcb", "recovery");
    wait_for("restart after a killed owner", || {
        visible_window(&x, root, recovery.0.id())
    });
}
