//! What a report says about this Linux system: the distribution's name, the desktop and its
//! session type, and the state of each thread of this process.

use std::fs;
use std::path::Path;

/// `PRETTY_NAME` of os-release, or the kernel's name.
pub fn os_name() -> String {
    ["/etc/os-release", "/usr/lib/os-release"]
        .iter()
        .find_map(|path| fs::read_to_string(path).ok())
        .and_then(|text| pretty_name(&text))
        .unwrap_or_else(|| std::env::consts::OS.into())
}

fn pretty_name(os_release: &str) -> Option<String> {
    os_release
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|v| v.trim_matches('"').to_owned())
}

/// The desktop's name and its session type (`wayland`, `x11`); "unknown" where the session
/// does not say.
pub fn desktop_session() -> (String, String) {
    let var = |name| std::env::var(name).unwrap_or_else(|_| "unknown".into());
    (var("XDG_CURRENT_DESKTOP"), var("XDG_SESSION_TYPE"))
}

/// The kernel's version as `major.minor` (`6.18`): what a usage report says about the system.
pub fn os_version() -> Option<String> {
    let release = fs::read_to_string("/proc/sys/kernel/osrelease").ok()?;
    major_minor(release.trim())
}

fn major_minor(release: &str) -> Option<String> {
    let mut parts = release.split(|c: char| !c.is_ascii_digit());
    let (major, minor) = (parts.next()?, parts.next()?);
    (!major.is_empty() && !minor.is_empty()).then(|| format!("{major}.{minor}"))
}

/// The maker of the GPU that drives the display, from its PCI vendor ID: `nvidia`, `amd`,
/// `intel` or `other`. The boot display's card wins when there are several.
pub fn gpu_vendor() -> Option<&'static str> {
    let cards = fs::read_dir("/sys/class/drm").ok()?;
    let mut found: Option<(bool, &'static str)> = None;
    for card in cards.filter_map(|e| e.ok()) {
        let name = card.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let device = card.path().join("device");
        let Ok(vendor) = fs::read_to_string(device.join("vendor")) else {
            continue;
        };
        let boot = fs::read_to_string(device.join("boot_vga")).is_ok_and(|b| b.trim() == "1");
        let maker = vendor_name(vendor.trim());
        if found.is_none_or(|(was_boot, _)| boot && !was_boot) {
            found = Some((boot, maker));
        }
    }
    found.map(|(_, maker)| maker)
}

fn vendor_name(pci_id: &str) -> &'static str {
    match pci_id {
        "0x10de" => "nvidia",
        "0x1002" => "amd",
        "0x8086" => "intel",
        _ => "other",
    }
}

/// One line for each thread of this process, from `/proc/self/task`: id, name, state and the
/// kernel function it waits in.
pub fn threads() -> String {
    let Ok(entries) = fs::read_dir("/proc/self/task") else {
        return "(not readable)\n".into();
    };
    let mut ids: Vec<u64> = entries
        .filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok())
        .collect();
    ids.sort();
    let mut out = String::new();
    for id in ids {
        let task = Path::new("/proc/self/task").join(id.to_string());
        let read = |name: &str| {
            fs::read_to_string(task.join(name)).map_or_else(|_| "?".into(), |t| t.trim().to_owned())
        };
        out += &format!(
            "{id} {} {} {}\n",
            read("comm"),
            state(&read("stat")),
            read("wchan")
        );
    }
    out
}

/// The state letter of a `stat` line; the name before it is in parentheses and may hold spaces.
fn state(stat: &str) -> &str {
    stat.rsplit_once(") ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .unwrap_or("?")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernel_version_is_major_minor() {
        assert_eq!(major_minor("6.18.2-arch1-1").as_deref(), Some("6.18"));
        assert_eq!(major_minor("7.3.5-arch1-1").as_deref(), Some("7.3"));
        assert_eq!(major_minor("weird"), None);
    }

    #[test]
    fn pci_vendors_have_names() {
        assert_eq!(vendor_name("0x10de"), "nvidia");
        assert_eq!(vendor_name("0x1234"), "other");
    }

    #[test]
    fn the_pretty_name_loses_its_quotes() {
        assert_eq!(
            pretty_name("NAME=\"Fedora Linux\"\nPRETTY_NAME=\"Fedora Linux 43 (Workstation)\"\n"),
            Some("Fedora Linux 43 (Workstation)".into())
        );
        assert_eq!(pretty_name("NAME=x\n"), None);
    }

    #[test]
    fn the_state_follows_a_name_with_spaces_and_parentheses() {
        assert_eq!(state("42 (QSGRenderThread) S 1 2 3"), "S");
        assert_eq!(state("7 (Web (x) y) D 1"), "D");
        assert_eq!(state(""), "?");
    }

    #[test]
    fn this_process_lists_its_threads() {
        let text = threads();
        let me = std::process::id().to_string();
        assert!(
            text.lines().any(|l| l.starts_with(&format!("{me} "))),
            "{text}"
        );
    }
}
