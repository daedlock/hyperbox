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

const FORCE_GBM: &str = "QTWEBENGINE_FORCE_USE_GBM";

/// Gives Chromium GBM buffers when NVIDIA's driver draws the window (docs/adr/0020). Qt
/// WebEngine turns GBM off for that driver, so Chromium draws with Vulkan, and that path
/// deadlocks the window: the render thread waits for the GPU thread while it holds the
/// compositor lock that the GPU thread needs when a web view starts or ends. With GBM, Chromium
/// hands each frame over as a dma-buf, and no thread waits for another. Pages stay on the GPU.
/// A user who sets `QTWEBENGINE_FORCE_USE_GBM` keeps their choice.
///
/// # Safety
/// Sets an environment variable: call it before any other thread starts.
pub unsafe fn configure_chromium() {
    if std::env::var_os(FORCE_GBM).is_some() {
        return;
    }
    if nvidia_renders(&render_node_drivers(), |name| std::env::var_os(name)) {
        // SAFETY: the caller promises that no other thread runs yet.
        unsafe { std::env::set_var(FORCE_GBM, "1") };
        log::info!(
            "mail pages use GBM buffers: Qt WebEngine's Vulkan path deadlocks with NVIDIA's driver"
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
}
