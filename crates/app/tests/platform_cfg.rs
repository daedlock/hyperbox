//! Platform code lives in platform modules. A `target_os` cfg outside them is easy to leave
//! behind: when a Linux-only module went, its `#[cfg(target_os = "linux")]` stayed on the next
//! module, and only the macOS release build found out. This test walks the app and desktop
//! crates' sources and fails on every `target_os` cfg outside the allowed files, so a stray one
//! fails on the next test run, on any system.

use std::path::{Path, PathBuf};

/// Where a `target_os` cfg may be in `crates/app/src` (paths relative to `src`; a folder ends
/// with `/`): the platform module, and the files named here with their reason.
const APP_ALLOWED: &[&str] = &[
    "platform/",
    // glibc's `mallopt` has no platform abstraction to hide behind: the heap tuning is glibc's.
    "memory.rs",
    // Temporary: a later refactor moves the Tray's forms (the StatusNotifierItem, the menu bar
    // item), the test notification's AppKit steps and the launcher socket's path behind the
    // platform too, and removes them here.
    "instance.rs",
    "notifications.rs",
    "tray.rs",
];

/// Where a `target_os` cfg may be in `crates/desktop/src`: the module list, the two modules
/// whose whole purpose is one desktop's protocol (D-Bus notifications and D-Bus activation).
const DESKTOP_ALLOWED: &[&str] = &["lib.rs", "notifications.rs", "application.rs"];

#[test]
fn target_os_cfgs_are_in_platform_modules() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut strays = Vec::new();
    strays.extend(stray_cfgs(&crates.join("app/src"), APP_ALLOWED));
    strays.extend(stray_cfgs(&crates.join("desktop/src"), DESKTOP_ALLOWED));
    assert!(
        strays.is_empty(),
        "target_os cfgs outside the platform modules (move them to a platform module, \
         or allow the file in tests/platform_cfg.rs with its reason):\n{}",
        strays.join("\n")
    );
}

/// Every line with `target_os` (outside comments) under `src` whose file is not in `allowed`
/// (paths relative to `src`; an entry that ends with `/` allows a folder), as `path:line: text`.
fn stray_cfgs(src: &Path, allowed: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    for file in rust_files(src) {
        let relative = file
            .strip_prefix(src)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let is_allowed = |entry: &&str| match entry.strip_suffix('/') {
            Some(folder) => {
                relative.starts_with(folder) && relative[folder.len()..].starts_with('/')
            }
            None => *entry == relative,
        };
        if allowed.iter().any(is_allowed) {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        for (index, line) in text.lines().enumerate() {
            // The code before a line comment: a cfg can span lines, so every `target_os` counts.
            let code = line.split("//").next().unwrap_or_default();
            if code.contains("target_os") {
                found.push(format!("{relative}:{}: {}", index + 1, line.trim()));
            }
        }
    }
    found
}

fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

#[test]
fn the_check_sees_a_stray_cfg() {
    let dir = std::env::temp_dir().join(format!("hyperbox-platform-cfg-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("nested")).unwrap();
    std::fs::write(
        dir.join("nested/stray.rs"),
        "#[cfg(target_os = \"linux\")]\nmod x;\n// target_os in a comment is fine\n\
         fn f() -> bool { cfg!(target_os = \"macos\") }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("allowed.rs"),
        "#[cfg(target_os = \"linux\")]\nmod y;\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("home/deep")).unwrap();
    std::fs::write(
        dir.join("home/deep/fine.rs"),
        "#[cfg(target_os = \"linux\")]\nmod z;\n",
    )
    .unwrap();
    let strays = stray_cfgs(&dir, &["allowed.rs", "home/"]);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(
        strays,
        [
            "nested/stray.rs:1: #[cfg(target_os = \"linux\")]",
            "nested/stray.rs:4: fn f() -> bool { cfg!(target_os = \"macos\") }",
        ]
    );
}
