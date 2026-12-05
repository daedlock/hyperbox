//! Hands a file to macOS with `open`: the default app for its type, or the Finder with the file
//! selected. The Finder's own "Open With" menu is the app chooser, so "Open with" shows the
//! file there.

use std::path::Path;

async fn open(args: &[&str], path: &Path) -> Result<(), String> {
    let status = tokio::process::Command::new("/usr/bin/open")
        .args(args)
        .arg(path)
        .status()
        .await
        .map_err(|e| format!("open did not start: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("open ended with {status}"))
    }
}

/// Opens `path` in the default app for its type; `ask` shows it in the Finder instead, where
/// the person picks the app.
pub async fn open_file(path: &Path, ask: bool) -> Result<(), String> {
    if ask {
        show_in_folder(path).await
    } else {
        open(&[], path).await
    }
}

/// Shows the folder of `path` in the Finder, with the file selected.
pub async fn show_in_folder(path: &Path) -> Result<(), String> {
    open(&["-R"], path).await
}
