//! Hands a file to the desktop through the XDG desktop portal's OpenURI interface (HB-142,
//! attachments.md): "Open in app" (the default app, read-only), "Open with" (the desktop's app
//! chooser) and "Show in folder" (the file manager, with the file selected). The portal gets an
//! open file descriptor, never a path or a URL, so it works in a sandbox too.

use std::path::Path;

use ashpd::desktop::ResponseError;
use ashpd::desktop::open_uri::{OpenDirectoryRequest, OpenFileRequest};

/// Opens `path` in the desktop's default app for its type; `ask` shows the app chooser first.
/// The app gets the file read-only. A choice the person cancels is not an error; an error says
/// why the portal could not take the file.
pub async fn open_file(path: &Path, ask: bool) -> Result<(), String> {
    let call = async {
        let file = std::fs::File::open(path)?;
        OpenFileRequest::default()
            .ask(ask)
            .writeable(false)
            .send_file(&file)
            .await?
            .response()
    };
    done(call.await)
}

/// Shows the folder of `path` in the file manager, with the file selected.
pub async fn show_in_folder(path: &Path) -> Result<(), String> {
    let call = async {
        let file = std::fs::File::open(path)?;
        OpenDirectoryRequest::default()
            .send(&file)
            .await?
            .response()
    };
    done(call.await)
}

fn done(result: ashpd::Result<()>) -> Result<(), String> {
    match result {
        Ok(()) | Err(ashpd::Error::Response(ResponseError::Cancelled)) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}
