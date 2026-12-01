//! Qt WebEngine set-up for the reader's HTML mail (docs/adr/0007, docs/adr/0020).

use std::ffi::OsString;
use std::path::Path;

#[cxx_qt::bridge]
pub mod ffi {
    unsafe extern "C++" {
        include!("webengine.h");
        /// Sets up Qt WebEngine for Qt Quick. Call before the QGuiApplication exists.
        fn hyperbox_app_init_webengine();
    }
}

const FLAGS: &str = "QTWEBENGINE_CHROMIUM_FLAGS";
const DISABLE_GPU: &str = "--disable-gpu";

/// Makes Chromium draw mail pages on the CPU when NVIDIA's driver draws the window
/// (docs/adr/0020). Qt WebEngine turns GBM off for that driver, so Chromium draws with Vulkan,
/// and that path deadlocks the window: the render thread waits for the GPU thread while it
/// holds the compositor lock that the GPU thread needs when a web view starts or ends. The
/// software path never waits for the GPU thread.
///
/// # Safety
/// Sets an environment variable: call it before any other thread starts.
pub unsafe fn configure_chromium() {
    // A user who forces GBM on chose the path without the deadlock.
    if std::env::var_os("QTWEBENGINE_FORCE_USE_GBM").is_some() {
        return;
    }
    let renders = nvidia_renders(&render_node_drivers(), |name| std::env::var_os(name));
    if !renders {
        return;
    }
    let current = std::env::var_os(FLAGS).unwrap_or_default();
    if let Some(flags) = with_disable_gpu(&current) {
        // SAFETY: the caller promises that no other thread runs yet.
        unsafe { std::env::set_var(FLAGS, flags) };
        log::info!(
            "mail pages draw on the CPU: Qt WebEngine's GPU path deadlocks with NVIDIA's driver"
        );
    }
}

/// The kernel driver of each DRM render node, in node order (`renderD128` first).
fn render_node_drivers() -> Vec<String> {
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    let mut nodes: Vec<String> = entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("renderD"))
        .collect();
    nodes.sort();
    nodes
        .iter()
        .filter_map(|node| {
            let link = Path::new("/sys/class/drm").join(node).join("device/driver");
            let target = std::fs::read_link(link).ok()?;
            Some(target.file_name()?.to_string_lossy().into_owned())
        })
        .collect()
}

/// Whether NVIDIA's own driver (not nouveau) draws the window. EGL takes the first render node
/// unless the user offloads to the NVIDIA GPU of a laptop with two GPUs (PRIME render offload).
fn nvidia_renders(drivers: &[String], env: impl Fn(&str) -> Option<OsString>) -> bool {
    let set = |name: &str, value: &str| env(name).is_some_and(|v| v == value);
    if set("__NV_PRIME_RENDER_OFFLOAD", "1") || set("__GLX_VENDOR_LIBRARY_NAME", "nvidia") {
        return drivers.iter().any(|d| d == "nvidia");
    }
    drivers.first().is_some_and(|d| d == "nvidia")
}

/// `flags` with `--disable-gpu`, or `None` when it has the switch already.
fn with_disable_gpu(flags: &OsString) -> Option<OsString> {
    let text = flags.to_string_lossy();
    if text.split_whitespace().any(|f| f == DISABLE_GPU) {
        return None;
    }
    let mut out = flags.clone();
    if !text.trim().is_empty() {
        out.push(" ");
    }
    out.push(DISABLE_GPU);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drivers(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn no_env(_: &str) -> Option<OsString> {
        None
    }

    #[test]
    fn nvidia_alone_renders() {
        assert!(nvidia_renders(&drivers(&["nvidia"]), no_env));
    }

    #[test]
    fn other_drivers_do_not() {
        assert!(!nvidia_renders(&drivers(&["amdgpu"]), no_env));
        assert!(!nvidia_renders(&drivers(&["nouveau"]), no_env));
        assert!(!nvidia_renders(&[], no_env));
    }

    #[test]
    fn a_laptop_draws_on_its_first_gpu_unless_offloaded() {
        let hybrid = drivers(&["i915", "nvidia"]);
        assert!(!nvidia_renders(&hybrid, no_env));
        let offload = |name: &str| (name == "__NV_PRIME_RENDER_OFFLOAD").then(|| "1".into());
        assert!(nvidia_renders(&hybrid, offload));
        assert!(!nvidia_renders(&drivers(&["i915", "amdgpu"]), offload));
    }

    #[test]
    fn the_switch_joins_the_user_flags_once() {
        assert_eq!(
            with_disable_gpu(&OsString::new()),
            Some("--disable-gpu".into())
        );
        assert_eq!(
            with_disable_gpu(&"--enable-logging".into()),
            Some("--enable-logging --disable-gpu".into())
        );
        assert_eq!(with_disable_gpu(&"--a --disable-gpu".into()), None);
    }
}
