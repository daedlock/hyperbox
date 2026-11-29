//! The Microsoft tenant lookup: a domain that is a Microsoft Entra tenant gets an OpenID
//! document whose issuer names the tenant id; any other domain gets a 400 (`invalid_tenant`).
//! This finds Microsoft 365 for a work domain whose MX is a mail filter (Proofpoint,
//! Mimecast). It is not Autodiscover (docs/adr/0016 D8).

use serde_json::Value;

/// The document is a tenant's: its issuer is `https://login.microsoftonline.com/<tenant id>/v2.0`.
/// Sovereign clouds have other hosts and servers: they are not taken.
pub(super) fn is_tenant(body: &[u8]) -> bool {
    let Ok(document) = serde_json::from_slice::<Value>(body) else {
        return false;
    };
    document["issuer"]
        .as_str()
        .and_then(|issuer| issuer.strip_prefix("https://login.microsoftonline.com/"))
        .and_then(|rest| rest.strip_suffix("/v2.0"))
        .is_some_and(is_guid)
}

/// `8-4-4-4-12` hex digits.
fn is_guid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, len)| g.len() == len && g.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
pub(super) const TENANT: &str = r#"{"token_endpoint":"https://login.microsoftonline.com/72f988bf-86f1-41af-91ab-2d7cd011db47/oauth2/v2.0/token","issuer":"https://login.microsoftonline.com/72f988bf-86f1-41af-91ab-2d7cd011db47/v2.0","tenant_region_scope":"WW"}"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tenant_document_names_a_tenant_id() {
        assert!(is_tenant(TENANT.as_bytes()));
        for not in [
            r#"{"error":"invalid_tenant","error_description":"AADSTS90002: Tenant 'example.org' not found."}"#,
            r#"{"issuer":"https://login.microsoftonline.com/{tenantid}/v2.0"}"#,
            r#"{"issuer":"https://login.microsoftonline.com/common/v2.0"}"#,
            r#"{"issuer":"https://login.example.net/72f988bf-86f1-41af-91ab-2d7cd011db47/v2.0"}"#,
            r#"{"issuer":"https://login.microsoftonline.com/72f988bf-86f1-41af-91ab-2d7cd011db4/v2.0"}"#,
            r#"{"issuer":42}"#,
            "[]",
            "",
            "<html>",
        ] {
            assert!(!is_tenant(not.as_bytes()), "{not}");
        }
    }
}
