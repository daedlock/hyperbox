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
        }
        Action::Trash { remote_id } => {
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
