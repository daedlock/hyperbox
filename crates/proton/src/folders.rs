//! The folder list: Proton's labels and folders (`GET /core/v4/labels?Type=...`).

use std::collections::HashSet;

use crate::model::label::Label;
use hyperbox_core::contract::source::RemoteFolder;
use hyperbox_core::contract::{Error, Result};
use hyperbox_net::Lane;
use serde_json::Value;

use crate::api::Api;
use crate::error;
use crate::labels;

/// Proton's label types (the `Type` query parameter).
const MESSAGE_LABEL: &str = "1";
const MESSAGE_FOLDER: &str = "3";
const SYSTEM_FOLDER: &str = "4";

pub(crate) async fn list(api: &Api) -> Result<Vec<RemoteFolder>> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for kind in [SYSTEM_FOLDER, MESSAGE_LABEL, MESSAGE_FOLDER] {
        let value = api
            .get_json("/core/v4/labels", &[("Type", kind.to_owned())], Lane::Sync)
            .await?;
        let labels: Vec<Label> = serde_json::from_value(
            value
                .get("Labels")
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new())),
        )
        .map_err(|_| error::unreadable())?;
        for label in labels {
            if label.id.is_empty() || !seen.insert(label.id.clone()) {
                continue;
            }
            if let Some((role, name)) = labels::system(&label.id) {
                out.push(RemoteFolder {
                    remote_id: label.id,
                    name: name.into(),
                    role: Some(role),
                });
            } else if labels::is_folder(&label.id) {
                let name = if label.name.trim().is_empty() {
                    label.path.trim().to_owned()
                } else {
                    label.name.trim().to_owned()
                };
                if name.is_empty() {
                    continue;
                }
                out.push(RemoteFolder {
                    remote_id: label.id,
                    name,
                    role: None,
                });
            }
        }
    }
    if out.is_empty() {
        return Err(Error::Rejected(
            "Proton returned no folders for this account".into(),
        ));
    }
    // The Inbox first, so the engine's push or list order sees it first.
    out.sort_by_key(|f| f.role != Some(hyperbox_core::contract::model::FolderRole::Inbox));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::DEFAULT_BASE_URL;
    use crate::auth::ProtonSecret;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn lists_system_and_user_labels_once() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/core/v4/labels"))
            .and(query_param("Type", "4"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Code": 1000,
                "Labels": [
                    { "ID": "0", "Name": "Inbox", "Type": 4 },
                    { "ID": "3", "Name": "Trash", "Type": 4 },
                    { "ID": "5", "Name": "All Mail", "Type": 4 }
                ]
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/core/v4/labels"))
            .and(query_param("Type", "1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Code": 1000,
                "Labels": [
                    { "ID": "Label_1", "Name": "Work", "Type": 1 },
                    { "ID": "1", "Name": "All Drafts", "Type": 4 }
                ]
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/core/v4/labels"))
            .and(query_param("Type", "3"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Code": 1000,
                "Labels": [{ "ID": "Label_2", "Name": "Receipts", "Type": 3 }]
            })))
            .mount(&server)
            .await;

        let api = Api::new(
            ProtonSecret::new(
                DEFAULT_BASE_URL,
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ),
            None,
            Some(reqwest::Url::parse(&server.uri()).unwrap()),
        )
        .unwrap();
        let folders = list(&api).await.unwrap();
        let ids: Vec<&str> = folders.iter().map(|f| f.remote_id.as_str()).collect();
        assert!(ids.contains(&"0") && ids.contains(&"3") && ids.contains(&"5"));
        assert!(ids.contains(&"Label_1") && ids.contains(&"Label_2"));
        assert!(!ids.contains(&"1"));
        assert_eq!(folders[0].remote_id, "0");
        assert_eq!(
            folders[0].role,
            Some(hyperbox_core::contract::model::FolderRole::Inbox)
        );
    }
}
