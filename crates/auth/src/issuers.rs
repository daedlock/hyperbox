//! The OAuth issuers Hyperbox signs in with, as data (Thunderbird's `OAuth2Providers`, ADR 0016
//! D7): their pages, the client they need, how a sign-in proves the address, and the resources
//! that one refresh token gives access tokens for.

use url::Url;

use crate::config::{CLIENT_ID_VAR, CLIENT_SECRET_VAR, Endpoints, GMAIL_SCOPE};

/// The environment variable with the client id of the Hyperbox Microsoft Entra app. The app is a
/// public client: there is no secret.
pub const MICROSOFT_CLIENT_ID_VAR: &str = "HYPERBOX_MICROSOFT_CLIENT_ID";

/// IMAP with XOAUTH2 on Outlook.com and Microsoft 365.
pub const MICROSOFT_IMAP_SCOPE: &str = "https://outlook.office.com/IMAP.AccessAsUser.All";
/// SMTP with XOAUTH2 on Outlook.com and Microsoft 365.
pub const MICROSOFT_SMTP_SCOPE: &str = "https://outlook.office.com/SMTP.Send";
/// Read and write events through Microsoft Graph.
pub const MICROSOFT_CALENDAR_SCOPE: &str = "https://graph.microsoft.com/Calendars.ReadWrite";
/// Send mail through Microsoft Graph: an account whose mail is on Graph, or one on IMAP whose
/// tenant turned SMTP AUTH off.
pub const MICROSOFT_SEND_SCOPE: &str = "https://graph.microsoft.com/Mail.Send";
/// Read and change mail through Microsoft Graph (an account whose mail is on Graph).
pub const MICROSOFT_MAIL_SCOPE: &str = "https://graph.microsoft.com/Mail.ReadWrite";

/// A service that an access token is for. Microsoft gives one access token per resource, each
/// with its own expiry; Google's one access token covers every scope of the grant.
#[derive(Debug, PartialEq, Eq)]
pub struct Resource {
    pub audience: &'static str,
    pub scopes: &'static [&'static str],
}

/// Gmail over IMAP and SMTP. Google's access token is not bound to one resource.
pub static GOOGLE_MAIL: Resource = Resource {
    audience: "https://mail.google.com/",
    scopes: &[GMAIL_SCOPE],
};

/// IMAP and SMTP on `outlook.office.com`.
pub static MICROSOFT_MAIL: Resource = Resource {
    audience: "https://outlook.office.com",
    scopes: &[MICROSOFT_IMAP_SCOPE, MICROSOFT_SMTP_SCOPE],
};

/// The calendar and `sendMail` on `graph.microsoft.com`, for an account whose mail is on IMAP.
/// Its refresh asks for no `Mail.ReadWrite`: a grant from before the move to Graph has no consent for it,
/// and Microsoft refuses a refresh that asks for a scope the person did not allow.
pub static MICROSOFT_GRAPH: Resource = Resource {
    audience: "https://graph.microsoft.com",
    scopes: &[MICROSOFT_CALENDAR_SCOPE, MICROSOFT_SEND_SCOPE],
};

/// Mail, sending and the calendar on `graph.microsoft.com`, for an account whose mail is on
/// Graph. Every sign-in since the move to Graph allows its scopes.
pub static MICROSOFT_GRAPH_MAIL: Resource = Resource {
    audience: "https://graph.microsoft.com",
    scopes: &[
        MICROSOFT_CALENDAR_SCOPE,
        MICROSOFT_SEND_SCOPE,
        MICROSOFT_MAIL_SCOPE,
    ],
};

/// IMAP, POP and SMTP at an issuer of the open public client profile
/// (draft-ietf-mailmaint-oauth-public).
pub const MAIL_SCOPE: &str = "urn:ietf:params:oauth:scope:mail";
/// CalDAV at an issuer of the open public client profile.
pub const CALENDARS_SCOPE: &str = "urn:ietf:params:oauth:scope:calendars";

/// IMAP and SMTP on Fastmail. The audience is the IMAP host, as the issuer's
/// `protected_resources` names it.
pub static FASTMAIL_MAIL: Resource = Resource {
    audience: "imap.fastmail.com",
    scopes: &[MAIL_SCOPE],
};

/// CalDAV on Fastmail. One access token covers it and mail.
pub static FASTMAIL_CALENDAR: Resource = Resource {
    audience: "https://caldav.fastmail.com",
    scopes: &[CALENDARS_SCOPE],
};

/// JMAP (RFC 8620) mail and its submission.
pub const JMAP_SCOPES: [&str; 3] = [
    "urn:ietf:params:jmap:core",
    "urn:ietf:params:jmap:mail",
    "urn:ietf:params:jmap:submission",
];

/// JMAP on Fastmail. The same access token: the sign-in asks for these scopes next to
/// the mail scope, so an account can move to JMAP without a new consent. A sign-in that does
/// not get them still opens IMAP and SMTP.
pub static FASTMAIL_JMAP: Resource = Resource {
    audience: "https://api.fastmail.com",
    scopes: &JMAP_SCOPES,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssuerId {
    Google,
    Microsoft,
    Fastmail,
}

/// How the app proves itself at the token endpoint.
#[derive(Debug)]
pub enum ClientKind {
    /// An installed-app client with a secret from the configuration in `var`. Google requires
    /// the secret, though it says the secret of an installed app is not secret.
    WithSecret { var: &'static str },
    /// A public client: PKCE only, never a secret (Microsoft).
    Public,
    /// A public client that each device registers for itself at `url` (RFC 7591, the open
    /// public client profile): no client id in the configuration (Fastmail).
    DynamicRegistration { url: &'static str },
}

/// How a sign-in proves the account's address.
#[derive(Debug, PartialEq, Eq)]
pub enum IdentityClaim {
    /// The userinfo endpoint, with `email_verified` (Google).
    Userinfo,
    /// The `email` claim of the `id_token` that the token endpoint gives (Microsoft).
    IdTokenEmail,
}

/// One issuer. Every sign-in uses PKCE S256 and a loopback redirect.
#[derive(Debug)]
pub struct OAuthProfile {
    pub issuer: IssuerId,
    /// The name in messages: "Microsoft answered 400 …".
    pub name: &'static str,
    pub authorize: &'static str,
    pub token: &'static str,
    pub userinfo: &'static str,
    pub client: ClientKind,
    /// The environment variable with the client id. Empty for
    /// [`ClientKind::DynamicRegistration`].
    pub client_id_var: &'static str,
    /// The client file in the Hyperbox config folder (see [`crate::OAuthClient::from_config_for`]).
    /// Empty for [`ClientKind::DynamicRegistration`].
    pub client_file: &'static str,
    pub identity: IdentityClaim,
    /// Scopes for the identity and the refresh token, asked next to the resources' scopes.
    pub identity_scopes: &'static [&'static str],
    pub authorize_params: &'static [(&'static str, &'static str)],
    /// `prompt` when the person picks the account. Empty: no `prompt`.
    pub prompt: &'static str,
    /// What one refresh token gives. The first is the one a sign-in's access token is for.
    pub resources: &'static [&'static Resource],
    /// Each refresh asks for one resource's scopes (Microsoft). Else one refresh gives a token
    /// for every scope of the grant (Google).
    pub token_per_resource: bool,
    /// Where a work account's admin allows the app for the whole organization.
    pub admin_consent: Option<&'static str>,
}

/// Google: an installed-app client with its secret, the address from userinfo.
pub static GOOGLE: OAuthProfile = OAuthProfile {
    issuer: IssuerId::Google,
    name: "Google",
    authorize: "https://accounts.google.com/o/oauth2/v2/auth",
    token: "https://oauth2.googleapis.com/token",
    userinfo: "https://openidconnect.googleapis.com/v1/userinfo",
    client: ClientKind::WithSecret {
        var: CLIENT_SECRET_VAR,
    },
    client_id_var: CLIENT_ID_VAR,
    client_file: "google.env",
    identity: IdentityClaim::Userinfo,
    identity_scopes: &["openid", "email"],
    // A refresh token, every time: also when the person signed in before.
    authorize_params: &[("access_type", "offline")],
    prompt: "select_account consent",
    resources: &[&GOOGLE_MAIL],
    token_per_resource: false,
    admin_consent: None,
};

/// Microsoft: the `/common` authority (personal and work accounts), a public PKCE client, the
/// address from the `id_token`, and two services on one refresh token: IMAP and SMTP, and
/// Graph (with or without mail).
pub static MICROSOFT: OAuthProfile = OAuthProfile {
    issuer: IssuerId::Microsoft,
    name: "Microsoft",
    authorize: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
    token: "https://login.microsoftonline.com/common/oauth2/v2.0/token",
    userinfo: "https://graph.microsoft.com/oidc/userinfo",
    client: ClientKind::Public,
    client_id_var: MICROSOFT_CLIENT_ID_VAR,
    client_file: "microsoft.env",
    identity: IdentityClaim::IdTokenEmail,
    identity_scopes: &["openid", "email", "offline_access"],
    authorize_params: &[],
    prompt: "select_account",
    resources: &[&MICROSOFT_MAIL, &MICROSOFT_GRAPH, &MICROSOFT_GRAPH_MAIL],
    token_per_resource: true,
    admin_consent: Some("https://login.microsoftonline.com/organizations/adminconsent"),
};

/// Fastmail (checked 2026-11-20): a public client that each device registers for itself, PKCE,
/// the address from userinfo, and one access token for IMAP, SMTP and CalDAV. Sources:
/// - Metadata: https://api.fastmail.com/.well-known/oauth-authorization-server
/// - Native clients need no manual registration: https://www.fastmail.com/dev/
/// - The profile: https://datatracker.ietf.org/doc/draft-ietf-mailmaint-oauth-public/
pub static FASTMAIL: OAuthProfile = OAuthProfile {
    issuer: IssuerId::Fastmail,
    name: "Fastmail",
    authorize: "https://api.fastmail.com/oauth/authorize",
    token: "https://api.fastmail.com/oauth/refresh",
    userinfo: "https://api.fastmail.com/userinfo",
    client: ClientKind::DynamicRegistration {
        url: "https://api.fastmail.com/oauth/register",
    },
    client_id_var: "",
    client_file: "",
    identity: IdentityClaim::Userinfo,
    // The profile says: a client registers for `offline_access` when the issuer offers it.
    identity_scopes: &["openid", "email", "offline_access"],
    authorize_params: &[],
    prompt: "",
    resources: &[&FASTMAIL_MAIL, &FASTMAIL_CALENDAR, &FASTMAIL_JMAP],
    token_per_resource: false,
    admin_consent: None,
};

/// Every issuer with a client in the configuration, for lookups by client file.
pub(crate) static PROFILES: [&OAuthProfile; 2] = [&GOOGLE, &MICROSOFT];

impl OAuthProfile {
    /// The issuer's real endpoints.
    pub fn endpoints(&self) -> Endpoints {
        let url = |s: &str| Url::parse(s).expect("a valid constant URL");
        Endpoints {
            authorize: url(self.authorize),
            token: url(self.token),
            userinfo: url(self.userinfo),
        }
    }

    /// The position of `resource` in [`Self::resources`]. Two resources can share an audience
    /// with other scopes, so the whole resource must match.
    pub(crate) fn resource_index(&self, resource: &Resource) -> Option<usize> {
        self.resources.iter().position(|r| *r == resource)
    }

    /// The `scope` of a sign-in: the identity scopes, then each resource's scopes once.
    pub(crate) fn sign_in_scope(&self) -> String {
        let mut scopes: Vec<&str> = self.identity_scopes.to_vec();
        for scope in self.resources.iter().flat_map(|r| r.scopes) {
            if !scopes.contains(scope) {
                scopes.push(scope);
            }
        }
        scopes.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_constant_url_parses() {
        for profile in PROFILES.into_iter().chain([&FASTMAIL]) {
            profile.endpoints();
            if let Some(url) = profile.admin_consent {
                Url::parse(url).unwrap();
            }
        }
    }

    #[test]
    fn microsoft_asks_for_mail_calendar_and_a_refresh_token_in_one_sign_in() {
        assert_eq!(
            MICROSOFT.sign_in_scope(),
            "openid email offline_access https://outlook.office.com/IMAP.AccessAsUser.All \
             https://outlook.office.com/SMTP.Send https://graph.microsoft.com/Calendars.ReadWrite \
             https://graph.microsoft.com/Mail.Send https://graph.microsoft.com/Mail.ReadWrite"
        );
        assert_eq!(
            GOOGLE.sign_in_scope(),
            format!("openid email {GMAIL_SCOPE}")
        );
        assert_eq!(
            FASTMAIL.sign_in_scope(),
            "openid email offline_access urn:ietf:params:oauth:scope:mail \
             urn:ietf:params:oauth:scope:calendars urn:ietf:params:jmap:core \
             urn:ietf:params:jmap:mail urn:ietf:params:jmap:submission"
        );
    }

    #[test]
    fn resources_are_found_by_audience_and_scopes() {
        assert_eq!(MICROSOFT.resource_index(&MICROSOFT_GRAPH), Some(1));
        assert_eq!(MICROSOFT.resource_index(&MICROSOFT_GRAPH_MAIL), Some(2));
        assert_eq!(GOOGLE.resource_index(&MICROSOFT_GRAPH), None);
    }
}
