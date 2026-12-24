//! The permissions that the token needs, and Cloudflare's page that makes such a token.

use reqwest::Url;
use serde::Serialize;

/// One permission of the token. These are the fewest that the set-up works with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// To find the domain.
    Zone,
    /// To see other mail services in the DNS records, and to add records of Hyperbox.
    Dns,
    /// Email Routing's own switch belongs to the settings of the zone.
    ZoneSettings,
    /// The rule that gives the mail of the address to the Worker.
    RoutingRules,
    /// The sending domain. It is a permission of the account, not of the zone.
    Sending,
    /// The R2 bucket with the mail.
    Storage,
    Workers,
}

/// A permission in the words of Cloudflare's list of token permissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Row {
    /// "Account" or "Zone": the policy of the token that holds it.
    pub scope: &'static str,
    pub group: &'static str,
    /// "Edit" or "Read". Cloudflare's token page also says "Write" for "Edit".
    pub access: &'static str,
}

impl Permission {
    pub const ALL: [Permission; 7] = [
        Permission::Workers,
        Permission::Storage,
        Permission::Sending,
        Permission::Zone,
        Permission::ZoneSettings,
        Permission::Dns,
        Permission::RoutingRules,
    ];

    pub fn row(self) -> Row {
        let (scope, group, access) = match self {
            Permission::Workers => ("Account", "Workers Scripts", "Edit"),
            Permission::Storage => ("Account", "Workers R2 Storage", "Edit"),
            Permission::Sending => ("Account", "Email Sending", "Edit"),
            Permission::Zone => ("Zone", "Zone", "Read"),
            Permission::ZoneSettings => ("Zone", "Zone Settings", "Edit"),
            Permission::Dns => ("Zone", "DNS", "Edit"),
            Permission::RoutingRules => ("Zone", "Email Routing Rules", "Edit"),
        };
        Row {
            scope,
            group,
            access,
        }
    }

    /// The key in a link to the token page. Cloudflare documents each one but `email_sending` and
    /// `email_routing_rule`; its page took those two on 2026-12-23. The page drops a key that it does
    /// not know without a word, and the sign-in then names the permission that is missing.
    fn key(self) -> &'static str {
        match self {
            Permission::Workers => "workers_scripts",
            Permission::Storage => "workers_r2",
            Permission::Sending => "email_sending",
            Permission::Zone => "zone",
            Permission::ZoneSettings => "zone_settings",
            Permission::Dns => "dns",
            Permission::RoutingRules => "email_routing_rule",
        }
    }
}

/// Cloudflare's page with a new token filled in. The link has the form that Cloudflare documents
/// (developers.cloudflare.com/fundamentals/api/how-to/account-owned-token-template, 2026-12-22).
pub fn token_page() -> String {
    let keys: Vec<serde_json::Value> = Permission::ALL
        .iter()
        .map(|p| serde_json::json!({ "key": p.key(), "type": p.row().access.to_lowercase() }))
        .collect();
    let mut url = Url::parse("https://dash.cloudflare.com/profile/api-tokens")
        .expect("the token page is a URL");
    url.query_pairs_mut()
        .append_pair("permissionGroupKeys", &serde_json::json!(keys).to_string())
        .append_pair("accountId", "*")
        .append_pair("zoneId", "all")
        .append_pair("name", "Hyperbox");
    url.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_page_asks_for_the_fewest_permissions() {
        let url = Url::parse(&token_page()).unwrap();
        let query: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        let keys: serde_json::Value = serde_json::from_str(&query["permissionGroupKeys"]).unwrap();
        assert_eq!(
            keys,
            serde_json::json!([
                { "key": "workers_scripts", "type": "edit" },
                { "key": "workers_r2", "type": "edit" },
                { "key": "email_sending", "type": "edit" },
                { "key": "zone", "type": "read" },
                { "key": "zone_settings", "type": "edit" },
                { "key": "dns", "type": "edit" },
                { "key": "email_routing_rule", "type": "edit" },
            ])
        );
        assert_eq!(query["accountId"], "*");
        assert_eq!(query["zoneId"], "all");
    }
}
