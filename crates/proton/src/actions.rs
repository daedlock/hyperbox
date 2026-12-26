//! Message actions on Proton: flags, labels/moves and trash. Proton keeps a message's id
//! through a move, so every action answers `Applied::Unchanged`.

use hyperbox_core::contract::Result;
use hyperbox_core::contract::source::{Action, Applied};
use hyperbox_net::Lane;
use serde_json::json;

use crate::auth::ProtonAccount;
use crate::labels::ids;

pub(crate) async fn apply(account: &ProtonAccount, action: &Action) -> Result<Applied> {
    match action {
        Action::SetFlags { remote_id, changes } => {
            if let Some(seen) = changes.seen {
                let path = if seen {
                    "/mail/v4/messages/read"
                } else {
                    "/mail/v4/messages/unread"
                };
                account
                    .api
                    .put_json(path, json!({ "IDs": [remote_id] }), Lane::Now)
                    .await?;
            }
            if let Some(starred) = changes.starred {
                let path = if starred {
                    "/mail/v4/messages/label"
                } else {
                    "/mail/v4/messages/unlabel"
                };
                account
                    .api
                    .put_json(
                        path,
                        json!({ "LabelID": ids::STARRED, "IDs": [remote_id] }),
                        Lane::Now,
                    )
                    .await?;
            }
        }
        Action::Move {
            remote_id,
            add,
            remove,
        } => {
            // Add the destination labels first: if the second step fails, the message is in
            // both places rather than in no folder at all.
            for label in add {
                if label.is_empty() || remove.contains(label) {
                    continue;
                }
                account
                    .api
                    .put_json(
                        "/mail/v4/messages/label",
                        json!({ "LabelID": label, "IDs": [remote_id] }),
                        Lane::Now,
                    )
                    .await?;
            }
            for label in remove {
                if label.is_empty() {
                    continue;
                }
                account
                    .api
                    .put_json(
                        "/mail/v4/messages/unlabel",
                        json!({ "LabelID": label, "IDs": [remote_id] }),
                        Lane::Now,
                    )
                    .await?;
            }
        }
        Action::Trash { remote_id } => {
            // Proton moves a message to Trash when it carries the Trash label; the server
            // removes its other folders. This is what the Proton web client sends.
            account
                .api
                .put_json(
                    "/mail/v4/messages/label",
                    json!({ "LabelID": ids::TRASH, "IDs": [remote_id] }),
                    Lane::Now,
                )
                .await?;
        }
    }
    Ok(Applied::Unchanged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Api, DEFAULT_BASE_URL};
    use crate::auth::ProtonSecret;
    use hyperbox_core::contract::model::FlagChanges;
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn account(server: &MockServer) -> ProtonAccount {
        let api = Api::new(
            ProtonSecret::new(
                DEFAULT_BASE_URL,
                "uid".into(),
                "access".into(),
                "refresh".into(),
                String::new(),
            ),
            None,
            Some(reqwest::Url::parse(&server.uri()).unwrap()),
        )
        .unwrap();
        ProtonAccount {
            api,
            keys: crate::crypto::keys::KeyStore { addresses: vec![] },
            email: "me@example.com".into(),
            addresses: vec!["me@example.com".into()],
        }
    }

    fn ok() -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(serde_json::json!({ "Code": 1000 }))
    }

    #[tokio::test]
    async fn flags_mark_read_unread_and_star() {
        let server = MockServer::start().await;
        Mock::given(method("PUT"))
            .and(path("/mail/v4/messages/read"))
            .and(body_json(serde_json::json!({ "IDs": ["m1"] })))
            .respond_with(ok())
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .and(path("/mail/v4/messages/unread"))
            .and(body_json(serde_json::json!({ "IDs": ["m1"] })))
            .respond_with(ok())
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .and(path("/mail/v4/messages/label"))
            .and(body_json(serde_json::json!({
                "LabelID": ids::STARRED, "IDs": ["m1"]
            })))
            .respond_with(ok())
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .and(path("/mail/v4/messages/unlabel"))
            .and(body_json(serde_json::json!({
                "LabelID": ids::STARRED, "IDs": ["m1"]
            })))
            .respond_with(ok())
            .expect(1)
            .mount(&server)
            .await;

        let account = account(&server).await;
        for (seen, starred) in [(true, true), (false, false)] {
            let action = Action::SetFlags {
                remote_id: "m1".into(),
                changes: FlagChanges {
                    seen: Some(seen),
                    starred: Some(starred),
                    answered: None,
                },
            };
            assert_eq!(apply(&account, &action).await.unwrap(), Applied::Unchanged);
        }
        server.verify().await;
    }

    #[tokio::test]
    async fn move_adds_the_destination_before_it_removes_the_source() {
        let server = MockServer::start().await;
        Mock::given(method("PUT"))
            .and(path("/mail/v4/messages/label"))
            .and(body_json(serde_json::json!({
                "LabelID": "Label_dest", "IDs": ["m1"]
            })))
            .respond_with(ok())
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .and(path("/mail/v4/messages/unlabel"))
            .and(body_json(serde_json::json!({
                "LabelID": "0", "IDs": ["m1"]
            })))
            .respond_with(ok())
            .expect(1)
            .mount(&server)
            .await;

        let account = account(&server).await;
        let action = Action::Move {
            remote_id: "m1".into(),
            add: vec![String::new(), "Label_dest".into()],
            remove: vec![String::new(), "0".into()],
        };
        assert_eq!(apply(&account, &action).await.unwrap(), Applied::Unchanged);
        let requests = server.received_requests().await.unwrap();
        let paths: Vec<&str> = requests.iter().map(|r| r.url.path()).collect();
        assert_eq!(
            paths,
            ["/mail/v4/messages/label", "/mail/v4/messages/unlabel"]
        );
    }

    #[tokio::test]
    async fn a_failed_move_add_leaves_the_source_intact() {
        let server = MockServer::start().await;
        Mock::given(method("PUT"))
            .and(path("/mail/v4/messages/label"))
            .respond_with(ResponseTemplate::new(500))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .and(path("/mail/v4/messages/unlabel"))
            .respond_with(ok())
            .expect(0)
            .mount(&server)
            .await;

        let account = account(&server).await;
        let action = Action::Move {
            remote_id: "m1".into(),
            add: vec!["Label_dest".into()],
            remove: vec!["0".into()],
        };
        assert!(apply(&account, &action).await.is_err());
        server.verify().await;
    }

    #[tokio::test]
    async fn trash_adds_protons_trash_label() {
        let server = MockServer::start().await;
        Mock::given(method("PUT"))
            .and(path("/mail/v4/messages/label"))
            .and(body_json(serde_json::json!({
                "LabelID": ids::TRASH, "IDs": ["m1"]
            })))
            .respond_with(ok())
            .expect(1)
            .mount(&server)
            .await;
        let account = account(&server).await;
        let action = Action::Trash {
            remote_id: "m1".into(),
        };
        assert_eq!(apply(&account, &action).await.unwrap(), Applied::Unchanged);
        server.verify().await;
    }
}
