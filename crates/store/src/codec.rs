//! How model values are written in database columns.

use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::FolderRole;
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub fn role(r: FolderRole) -> &'static str {
    match r {
        FolderRole::Inbox => "inbox",
        FolderRole::Sent => "sent",
        FolderRole::Drafts => "drafts",
        FolderRole::Archive => "archive",
        FolderRole::Trash => "trash",
        FolderRole::Spam => "spam",
        FolderRole::All => "all",
        FolderRole::Starred => "starred",
        FolderRole::Important => "important",
    }
}

/// A column read back into a model enum.
pub struct Column<T>(pub T);

impl FromSql for Column<FolderRole> {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        use FolderRole::*;
        let s = value.as_str()?;
        [
            Inbox, Sent, Drafts, Archive, Trash, Spam, All, Starred, Important,
        ]
        .into_iter()
        .find(|&r| role(r) == s)
        .map(Column)
        .ok_or(FromSqlError::InvalidType)
    }
}

/// A JSON text column.
pub struct Json<T>(pub T);

impl<T: DeserializeOwned> FromSql for Json<T> {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        serde_json::from_str(value.as_str()?)
            .map(Json)
            .map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

pub fn json<T: Serialize + ?Sized>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|e| Error::Storage(e.to_string()))
}

/// A unit enum as its serde name in a text column ("google", "calendar_read").
pub fn word<T: Serialize>(value: &T) -> Result<String, Error> {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(word)) => Ok(word),
        _ => Err(Error::Storage("a word column takes a unit enum".into())),
    }
}

/// A [`word`] column read back.
pub struct Word<T>(pub T);

impl<T: DeserializeOwned> FromSql for Word<T> {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        serde_json::from_value(serde_json::Value::String(value.as_str()?.to_owned()))
            .map(Word)
            .map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}
