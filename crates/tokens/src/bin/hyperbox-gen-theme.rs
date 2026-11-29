//! Writes crates/ui/qml/foundation/Theme.qml (from crates/tokens/data/tokens.json) and Icons.qml (from the icon
//! table in the Hyperbox UI bundle.js).
//! `--check` writes nothing and fails when a generated file is missing or out of date.

use std::process::ExitCode;

fn main() -> ExitCode {
    let check = std::env::args().any(|a| a == "--check");
    let files = match hyperbox_tokens::default_outputs() {
        Ok(files) => files,
        Err(e) => {
            eprintln!("hyperbox-gen-theme: {e}");
            return ExitCode::FAILURE;
        }
    };
    let root = hyperbox_tokens::ui_crate_dir();
    let mut stale = 0;
    for (path, bytes) in &files {
        let full = root.join(path);
        if std::fs::read(&full).ok().as_deref() == Some(bytes.as_slice()) {
            continue;
        }
        if check {
            eprintln!("out of date: crates/ui/{}", path.display());
            stale += 1;
            continue;
        }
        if let Err(e) = full
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&full, bytes))
        {
            eprintln!("hyperbox-gen-theme: {}: {e}", full.display());
            return ExitCode::FAILURE;
        }
        println!("wrote crates/ui/{}", path.display());
    }
    if stale > 0 {
        eprintln!("run: cargo run -p hyperbox-tokens --bin hyperbox-gen-theme");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
