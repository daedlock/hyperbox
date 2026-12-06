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
