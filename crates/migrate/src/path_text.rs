//! Paths in JSON. A run keeps its sources as JSON to go on after a restart, and a path need not
//! be UTF-8 (an old profile's Latin-1 folder name), which serde refuses to write. A UTF-8 path is
//! a string; any other is `{"bytes": [...]}` of its own bytes, and reads back the same.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Form {
    Text(String),
    Bytes { bytes: Vec<u8> },
}

pub(crate) fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
    match path.to_str() {
        Some(text) => serializer.serialize_str(text),
        None => Form::Bytes {
            bytes: path.as_os_str().as_bytes().to_vec(),
        }
        .serialize(serializer),
    }
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
    Ok(match Form::deserialize(deserializer)? {
        Form::Text(text) => PathBuf::from(text),
        Form::Bytes { bytes } => PathBuf::from(OsString::from_vec(bytes)),
    })
}

#[cfg(test)]
mod tests {
    use crate::LocalStore;
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    #[test]
    fn a_store_whose_names_are_not_utf8_reads_back_from_json_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir
            .path()
            .join(OsString::from_vec(b"Archiv f\xfcr 2019".to_vec()));
        std::fs::create_dir(&root).unwrap();
        let mbox = "From lina@example.com Tue Dec  1 10:00:00 2026\nFrom: lina@example.com\n\
                    Subject: Hi\n\nHi\n";
        std::fs::write(root.join(OsString::from_vec(b"Gr\xfc\xdfe".to_vec())), mbox).unwrap();
        std::fs::write(root.join("Inbox"), mbox).unwrap();
        let store = LocalStore::from_path(&root).unwrap();
        assert_eq!(store.folders.len(), 2);

        let json = serde_json::to_string(&store).unwrap();
        let back: LocalStore = serde_json::from_str(&json).unwrap();
        assert_eq!(back, store);
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(value["root"]["bytes"].is_array(), "{value}");
        assert!(value["folders"][0]["location"]["bytes"].is_array(), "{value}");
    }

    #[test]
    fn a_utf8_path_is_a_plain_string() {
        let store = LocalStore {
            label: "Mail".into(),
            format: crate::StoreFormat::Eml,
            root: "/home/ana/Mail".into(),
            folders: Vec::new(),
        };
        let value = serde_json::to_value(&store).unwrap();
        assert_eq!(value["root"], "/home/ana/Mail");
        let back: LocalStore = serde_json::from_value(value).unwrap();
        assert_eq!(back, store);
    }
}
