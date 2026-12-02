//! The sandbox of the HTML reader (Chromium in Qt WebEngine, docs/adr/0007). It needs user
//! namespaces. Ubuntu 23.10 and later let a program use them only when an AppArmor profile allows
//! it; without one, Qt WebEngine runs its renderers with the seccomp filter only, without the
//! namespace layer (seen on Ubuntu 24.04, 2026-11-29). Hyperbox never runs the reader with a part
//! of its sandbox off (docs/adr/0017, risk 2): [`check`] finds the block before Qt WebEngine
//! starts, so the app can tell the person the one-time fix and stop.

use std::path::Path;

/// The sysctl that Ubuntu uses to restrict user namespaces.
const RESTRICT: &str = "/proc/sys/kernel/apparmor_restrict_unprivileged_userns";

/// The profile name in `/etc/apparmor.d`.
pub const PROFILE_NAME: &str = "hyperbox";

/// Why the sandbox cannot start, as a text for the person. `None`: it can start.
/// Call before any thread exists: it forks.
pub fn check() -> Option<String> {
    // Qt WebEngine starts no sandbox when its environment says so (a container that runs as
    // root, as CI does). Chromium then does not stop the app, so there is nothing to report;
    // Hyperbox itself never sets this.
    if std::env::var_os("QTWEBENGINE_DISABLE_SANDBOX").is_some() {
        return None;
    }
    if std::fs::read_to_string(RESTRICT).is_ok_and(|v| v.trim() == "1") && !namespaces_work() {
        return Some(match std::env::var_os("APPIMAGE") {
            Some(path) => format!(
                "This system (AppArmor) blocks the sandbox of Hyperbox's mail reader. Allow it once \
                 with an AppArmor profile; run in a terminal:\n\n  \"{0}\" --apparmor-profile | \
                 sudo tee /etc/apparmor.d/{PROFILE_NAME} >/dev/null && sudo apparmor_parser -r \
                 /etc/apparmor.d/{PROFILE_NAME}\n\nDo it again if you move the AppImage.",
                Path::new(&path).display()
            ),
            None => "This system (AppArmor) blocks the sandbox of Hyperbox's mail reader. \
                     Install the AppArmor profile from the package, or see \
                     https://hyperbox.email/install"
                .to_owned(),
        });
    }
    None
}

/// Makes a user namespace, then a mount namespace in it, in a child process, as Chromium's
/// sandbox does. AppArmor's restriction lets the user namespace exist but moves the process to
/// the `unprivileged_userns` profile, which takes its capabilities, so the second step fails.
/// One `unshare` call with both flags passes: its capability check runs before the move (seen on
/// Ubuntu 24.04, 2026-11-29).
fn namespaces_work() -> bool {
    // SAFETY: no other thread exists (see `check`); the child only calls unshare and _exit.
    unsafe {
        match libc::fork() {
            -1 => true, // Cannot tell; Chromium reports it if it fails.
            0 => {
                let ok = libc::unshare(libc::CLONE_NEWUSER) == 0
                    && libc::unshare(libc::CLONE_NEWNS) == 0;
                libc::_exit(if ok { 0 } else { 1 })
            }
            child => {
                let mut status = 0;
                libc::waitpid(child, &mut status, 0) == child
                    && libc::WIFEXITED(status)
                    && libc::WEXITSTATUS(status) == 0
            }
        }
    }
}

/// `hyperbox --apparmor-profile`: the profile that lets the AppImage at `path` (and the processes
/// it starts) use user namespaces. `flags=(unconfined)` adds no other rule: the app runs as
/// without AppArmor, as Ubuntu's own profiles for Chromium-based browsers do. `None` when the
/// path has a character that the profile would read as a pattern or cannot hold.
pub fn apparmor_profile(path: &str) -> Option<String> {
    if !path.starts_with('/') || path.contains(['"', '*', '?', '[', ']', '{', '}', '^', '\n', '\\'])
    {
        return None;
    }
    Some(format!(
        "# Hyperbox: lets the sandbox of its mail reader (Qt WebEngine) use user namespaces.\n\
         abi <abi/4.0>,\n\
         include <tunables/global>\n\
         \n\
         profile {PROFILE_NAME} \"{path}\" flags=(unconfined) {{\n  \
           userns,\n\
         \n  \
           include if exists <local/{PROFILE_NAME}>\n\
         }}\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_names_the_path_and_allows_user_namespaces() {
        let text = apparmor_profile("/home/me/Apps/Hyperbox x86_64.AppImage").unwrap();
        assert!(
            text.contains(
                "profile hyperbox \"/home/me/Apps/Hyperbox x86_64.AppImage\" flags=(unconfined) {"
            ),
            "{text}"
        );
        assert!(text.contains("\n  userns,\n"), "{text}");
        assert!(text.contains("abi <abi/4.0>,"));
    }

    #[test]
    fn a_path_the_profile_would_read_as_a_pattern_gets_none() {
        for path in [
            "relative.AppImage",
            "/a/*.AppImage",
            "/a\"b",
            "/a/{x}",
            "/a/[1]",
        ] {
            assert_eq!(apparmor_profile(path), None, "{path}");
        }
    }
}
