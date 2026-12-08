//! What a report says about this Mac: the product name and version, the desktop (Aqua) and the
//! threads of this process.

/// "macOS 26.1" (`sw_vers`), or "macOS" when it does not answer.
pub fn os_name() -> String {
    let version = std::process::Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned());
    match version {
        Some(version) => format!("macOS {version}"),
        None => "macOS".into(),
    }
}

/// The macOS version (`26.1`), from `sw_vers`.
pub fn os_version() -> Option<String> {
    let out = std::process::Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .ok()?;
    let version = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (out.status.success() && !version.is_empty()).then_some(version)
}

/// Apple silicon draws with Apple's GPU; an Intel Mac's maker is not read.
pub fn gpu_vendor() -> Option<&'static str> {
    (std::env::consts::ARCH == "aarch64").then_some("apple")
}

/// The desktop is Aqua, and the session Cocoa's.
pub fn desktop_session() -> (String, String) {
    ("Aqua".into(), "cocoa".into())
}

/// macOS has no `/proc`: a thread list wants Mach's `task_threads`, which no report reads yet.
pub fn threads() -> String {
    "(not available on this system)\n".into()
}
