//! A file or folder that the person picks: which kind of mail store it is.

use crate::found::{LocalFolder, LocalStore, MaildirFlavor, StoreFormat};
use crate::tree;
use std::io::{self, Read};
use std::path::Path;

/// A file Hyperbox does not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsupportedFormat {
    /// An Outlook data file (`.pst`, `.ost`).
    Pst,
    /// An Outlook for Mac export.
    Olm,
    /// An old Thunderbird address book (Mork).
    Mab,
    Unknown,
}

#[derive(Debug)]
pub enum FromPathError {
    /// `hint` tells the person what to do, in plain words.
    Unsupported {
        format: UnsupportedFormat,
        hint: &'static str,
    },
    Io(io::Error),
}

impl std::fmt::Display for FromPathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FromPathError::Unsupported { hint, .. } => f.write_str(hint),
            FromPathError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for FromPathError {}

impl UnsupportedFormat {
    fn hint(self) -> &'static str {
        match self {
            UnsupportedFormat::Pst => {
                "Hyperbox cannot read Outlook data files. Use readpst to change it to mbox files \
                 (readpst -r -o <folder> <file.pst>), then import that folder."
            }
            UnsupportedFormat::Olm => {
                "Hyperbox cannot read Outlook for Mac exports. Add the account to Hyperbox, or \
                 drag the messages from Outlook to a folder and import that folder."
            }
            UnsupportedFormat::Mab => {
                "This is an old Thunderbird address book. Hyperbox does not import contacts yet."
            }
            UnsupportedFormat::Unknown => {
                "Hyperbox found no mail here. Pick an mbox file, a Maildir folder, or a folder \
                 of .eml or .emlx files."
            }
        }
    }

    fn error(self) -> FromPathError {
        FromPathError::Unsupported {
            format: self,
            hint: self.hint(),
        }
    }
}

impl LocalStore {
    /// The store in a file or folder the person picked: an mbox file, a Maildir, a folder of
    /// mbox files, an Apple Mail `.mbox` folder, `.emlx` or `.eml` files, or an MH folder.
    pub fn from_path(path: &Path) -> Result<LocalStore, FromPathError> {
        let meta = std::fs::metadata(path).map_err(FromPathError::Io)?;
        let label = tree::dir_name(path);
        if meta.is_file() {
            return from_file(path, label);
        }
        let store = |format, folders: Vec<LocalFolder>| LocalStore {
            label: label.clone(),
            format,
            root: path.to_path_buf(),
            folders,
        };
        // An Apple Mail export: `Name.mbox/mbox`.
        let inner = path.join("mbox");
        if label.ends_with(".mbox") && inner.is_file() && tree::is_mbox_file(&inner) {
            let name = label.trim_end_matches(".mbox").to_owned();
            return Ok(store(StoreFormat::Mbox, vec![single(name, &inner)]));
        }
        if tree::is_maildir(path) {
            let flavor = MaildirFlavor::Plus;
            return Ok(store(
                StoreFormat::Maildir { flavor },
                tree::maildir_tree(path, flavor),
            ));
        }
        if let Some(stem) = label.strip_suffix(".mbox") {
            let mut folders = vec![single(stem.to_owned(), path)];
            for mut child in tree::emlx_tree(path) {
                child.path.insert(0, stem.to_owned());
                child.role = None;
                folders.push(child);
            }
            return Ok(store(StoreFormat::Emlx, folders));
        }
        let names: Vec<String> = std::fs::read_dir(path)
            .map_err(FromPathError::Io)?
            .filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned()))
            .collect();
        let emlx = tree::emlx_tree(path);
        if !emlx.is_empty() {
            return Ok(store(StoreFormat::Emlx, emlx));
        }
        let mbox = tree::mbox_tree(path);
        if mbox.iter().any(|f| f.bytes > 0) {
            return Ok(store(StoreFormat::Mbox, mbox));
        }
        let flavor = maildir_flavor(&names);
        let maildir = tree::maildir_tree(path, flavor);
        if !maildir.is_empty() {
            return Ok(store(StoreFormat::Maildir { flavor }, maildir));
        }
        let eml = tree::eml_tree(path);
        if !eml.is_empty() {
            return Ok(store(StoreFormat::Eml, eml));
        }
        let mh = tree::mh_tree(path);
        if !mh.is_empty() {
            return Ok(store(StoreFormat::Mh, mh));
        }
        Err(UnsupportedFormat::Unknown.error())
    }
}

/// The layout of a folder of Maildirs, from its children's names.
fn maildir_flavor(names: &[String]) -> MaildirFlavor {
    if names
        .iter()
        .any(|n| n.starts_with('.') && n.ends_with(".directory"))
    {
        MaildirFlavor::Kde
    } else if names.iter().any(|n| n.ends_with(".sbd")) {
        MaildirFlavor::Thunderbird
    } else {
        MaildirFlavor::Plain
    }
}

fn single(name: String, location: &Path) -> LocalFolder {
    LocalFolder {
        role: None,
        bytes: std::fs::metadata(location).map(|m| m.len()).unwrap_or(0),
        location: location.to_path_buf(),
        path: vec![name],
    }
}

fn from_file(path: &Path, label: String) -> Result<LocalStore, FromPathError> {
    let lower = label.to_ascii_lowercase();
    let mut start = Vec::with_capacity(64);
    std::fs::File::open(path)
        .and_then(|f| f.take(64).read_to_end(&mut start))
        .map_err(FromPathError::Io)?;
    if lower.ends_with(".pst") || lower.ends_with(".ost") || start.starts_with(b"!BDN") {
        return Err(UnsupportedFormat::Pst.error());
    }
    if lower.ends_with(".olm") {
        return Err(UnsupportedFormat::Olm.error());
    }
    if lower.ends_with(".mab") || start.starts_with(b"// <!-- <mdb:mork") {
        return Err(UnsupportedFormat::Mab.error());
    }
    let stem = |suffix_len: usize| label[..label.len() - suffix_len].to_owned();
    let (format, name) = if start.starts_with(b"From ") {
        let name = match lower.strip_suffix(".mbox") {
            Some(_) => stem(5),
            None => label.clone(),
        };
        (StoreFormat::Mbox, name)
    } else if lower.ends_with(".emlx") {
        (StoreFormat::Emlx, stem(5))
    } else if crate::mail::is_eml_name(&label) {
        (StoreFormat::Eml, stem(4))
    } else {
        return Err(UnsupportedFormat::Unknown.error());
    };
    Ok(LocalStore {
        label: name.clone(),
        format,
        root: path.to_path_buf(),
        folders: vec![single(name, path)],
    })
}
