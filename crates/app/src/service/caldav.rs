//! Turns on the CalDAV calendar of an IMAP Account that was added without one (the calendar
//! page's "Connect calendar"). The mail password from the keyring opens it, as setup does
//! (`account_setup::find_calendar`); when the server refuses that password for the calendar
//! (a Fastmail app password made for mail only), the person gives a calendar password.
use super::Service;
use crate::account_setup::{caldav_discovered, caldav_host, find_home};
use hyperbox_auth::SecretKind;
use hyperbox_caldav::{CalDav, Credentials, Found};
use hyperbox_core::contract::{
    Error, Result,
    model::{Account, AccountId, CalendarBackend, CredentialRef, MailBackend, ServiceConfig},
};

/// An IMAP Account with a password and no calendar can turn its CalDAV calendar on: its
/// provider's CalDAV host, or the address's own discovery for a provider Hyperbox does not
/// know. A known provider without CalDAV (Proton) cannot.
pub(crate) fn can_connect(account: &Account) -> bool {
    if account.calendar.is_some()
        || account.mail.credential != CredentialRef::Password
        || !matches!(account.mail.backend, MailBackend::Imap(_))
    {
        return false;
    }
    let profile = hyperbox_providers::of_account(account);
    caldav_host(profile).is_some() || profile.key == hyperbox_providers::GENERIC.key
}

impl Service {
    /// Turns on the Account's CalDAV calendar: finds its home with the mail password, or with
    /// `calendar_password` (kept in the keyring) when the mail password did not open it, saves
    /// it in the Account and starts its sync; mail keeps running. `Error::Auth`: the password
    /// did not open the calendar; `NotFound`: the Account has no calendar Hyperbox can find.
    /// No error text holds a password or an address.
    ///
    /// The calendar is on only once the Account record is saved, the last step: a stop before
    /// it leaves the calendar off, and a calendar password kept before it is replaced by the
    /// next try (and removed with the Account).
    pub(crate) async fn connect_caldav_calendar(
        &self,
        id: AccountId,
        calendar_password: Option<String>,
    ) -> Result<()> {
        let secrets = self
            .secrets
            .clone()
            .ok_or_else(|| Error::Invalid("The demo cannot connect calendars.".into()))?;
        let account = self
            .account(id)
            .ok_or_else(|| Error::NotFound("This account was removed.".into()))?;
        if account.calendar.is_some() {
            return Ok(());
        }
        if !can_connect(&account) {
            return Err(Error::Invalid(
                "This account cannot connect a calendar.".into(),
            ));
        }
        let password = match &calendar_password {
            Some(password) => password.clone(),
            None => secrets
                .load(id, SecretKind::Password)
                .await?
                .ok_or_else(|| Error::Auth("The mail password is not in the keyring.".into()))?,
        };
        let user = match &account.mail.backend {
            MailBackend::Imap(endpoint) => endpoint.user.clone(),
            _ => account.address.clone(),
        };
        let credentials = || Credentials::new(user.as_str(), password.as_str());
        let net = self.backends.caldav_net();
        let discovery = hyperbox_caldav::Discovery::new(net.clone(), credentials())?;
        let service = match find_home(
            &discovery,
            &account.address,
            caldav_host(hyperbox_providers::of_account(&account)),
        )
        .await?
        {
            Found::Service(service) => service,
            // A host off the address's site needs the person's yes, which this page does not ask.
            Found::Unverified(_) => {
                return Err(Error::NotFound("No calendar was found.".into()));
            }
        };
        // The home must list: discovery can pass on a host that still refuses the calendar.
        CalDav::new(net, credentials(), service.home.clone(), service.quirks)?
            .calendars()
            .await?;

        let _change = self.account_changes.lock().await;
        let mut account = self
            .account(id)
            .ok_or_else(|| Error::NotFound("This account was removed.".into()))?;
        if account.calendar.is_some() {
            return Ok(());
        }
        if let Some(password) = &calendar_password {
            secrets
                .store(id, SecretKind::CalendarPassword, password)
                .await?;
        }
        account.calendar = Some(ServiceConfig {
            backend: CalendarBackend::CalDav {
                home_set: service.home.to_string(),
            },
            credential: if calendar_password.is_some() {
                CredentialRef::CalendarPassword
            } else {
                CredentialRef::SameAsMail
            },
            discovered: caldav_discovered(&service.quirks),
        });
        let source = self.backends.calendar(&account);
        self.save_accounts(vec![account]).await?;
        if let Err(e) = self.engine.set_calendar_source(id, source) {
            log::warn!("the calendar does not sync until the next start: {e}");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
