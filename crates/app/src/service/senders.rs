//! What the account page saves about sending: the name people see, the aliases and the
//! signatures (`compose::sender` keeps them in the Account). Gmail's own list of send-as
//! addresses fills them for a Google Account.

use hyperbox_core::contract::model::{Account, AccountId};
use hyperbox_core::contract::{Error, Result};

use super::Service;
use crate::compose::rich::Rich;
use crate::compose::sender::{self, Signature};

/// What Gmail's send-as list gives for one address.
pub(crate) struct Imported {
    pub address: String,
    pub name: String,
    pub primary: bool,
    pub signature: String,
}

/// Fills in what the person has not set: the name of the Account's own address, the aliases
/// with their names, and the signatures. Nothing the person set changes.
pub(crate) fn import(account: &mut Account, list: &[Imported]) {
    for entry in list {
        let own = entry.primary || entry.address.eq_ignore_ascii_case(&account.address);
        if own {
            if sender::sender_name(account).is_none() {
                sender::set_sender_name(account, &entry.name);
            }
        } else {
            let known = sender::addresses(account)
                .into_iter()
                .find(|a| a.email.eq_ignore_ascii_case(&entry.address));
            match known {
                Some(a) if a.name.is_some() => {}
                _ => {
                    if sender::save_identity(account, &entry.address, &entry.name).is_err() {
                        continue;
                    }
                }
            }
        }
        let address = if own {
            account.address.clone()
        } else {
            entry.address.clone()
        };
        if sender::signature(account, &address).is_none() {
            let html = Rich::parse(&entry.signature).editor_html();
            // An empty one is not saved.
            let _ = sender::set_signature(
                account,
                &address,
                Signature {
                    html,
                    for_new: true,
                    for_replies: true,
                    above_quote: true,
                },
            );
        }
    }
}

impl Service {
    /// Changes one Account with `change` and saves it, one change at a time.
    async fn change_account(
        &self,
        id: AccountId,
        change: impl FnOnce(&mut Account) -> std::result::Result<(), String>,
    ) -> Result<()> {
        let _changing = self.account_changes.lock().await;
        let mut account = self
            .account(id)
            .ok_or_else(|| Error::NotFound("This account is removed.".into()))?;
        change(&mut account).map_err(Error::Invalid)?;
        self.save_accounts(vec![account]).await
    }

    /// Saves the name people see with the Account's own address; empty removes it.
    pub async fn set_sender_name(&self, id: AccountId, name: &str) -> Result<()> {
        self.change_account(id, |a| {
            sender::set_sender_name(a, name);
            Ok(())
        })
        .await
    }

    /// Adds the alias `email` with `name`, or renames it.
    pub async fn save_identity(&self, id: AccountId, email: &str, name: &str) -> Result<()> {
        self.change_account(id, |a| sender::save_identity(a, email, name))
            .await
    }

    /// Removes the alias `email` and its signature.
    pub async fn remove_identity(&self, id: AccountId, email: &str) -> Result<()> {
        self.change_account(id, |a| {
            sender::remove_identity(a, email);
            Ok(())
        })
        .await
    }

    /// Saves the signature of the Account's address `email`; an empty one removes it.
    pub async fn save_signature(
        &self,
        id: AccountId,
        email: &str,
        signature: Signature,
    ) -> Result<()> {
        self.change_account(id, |a| sender::set_signature(a, email, signature))
            .await
    }

    /// Reads Gmail's send-as addresses of a Google Account and fills in what is not set.
    pub async fn import_gmail_identities(&self, id: AccountId) -> Result<()> {
        let account = self
            .account(id)
            .ok_or_else(|| Error::NotFound("This account is removed.".into()))?;
        let list: Vec<Imported> = self
            .backends
            .gmail_send_as(&account)
            .await?
            .into_iter()
            .map(|s| Imported {
                address: s.address,
                name: s.name,
                primary: s.primary,
                signature: s.signature,
            })
            .collect();
        self.change_account(id, |a| {
            import(a, &list);
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::Mode;

    fn entry(address: &str, name: &str, primary: bool, signature: &str) -> Imported {
        Imported {
            address: address.into(),
            name: name.into(),
            primary,
            signature: signature.into(),
        }
    }

    #[test]
    fn gmail_fills_in_only_what_the_person_did_not_set() {
        let mut account = hyperbox_demo::demo_accounts().remove(0);
        account.address = "me@example.com".into();
        sender::save_identity(&mut account, "sales@example.com", "Sales desk").unwrap();
        let list = [
            entry("me@example.com", "Hossam Ahmed", true, "<p>Hossam</p>"),
            entry("help@example.com", "Support", false, ""),
            entry(
                "sales@example.com",
                "Sales",
                false,
                "<div>Sales <b>team</b></div>",
            ),
        ];
        import(&mut account, &list);
        assert_eq!(
            sender::sender_name(&account).as_deref(),
            Some("Hossam Ahmed")
        );
        let names: Vec<_> = sender::addresses(&account)
            .into_iter()
            .map(|a| (a.email, a.name.unwrap_or_default()))
            .collect();
        assert_eq!(
            names,
            [
                ("me@example.com".to_string(), "Hossam Ahmed".to_string()),
                ("sales@example.com".into(), "Sales desk".into()),
                ("help@example.com".into(), "Support".into()),
            ]
        );
        assert!(sender::signature(&account, "help@example.com").is_none());
        let sales = sender::signature(&account, "sales@example.com").unwrap();
        assert!(sales.html.contains("<b>team</b>"), "{}", sales.html);

        // A second import changes nothing the person has.
        sender::set_sender_name(&mut account, "Hossam");
        import(&mut account, &list);
        assert_eq!(sender::sender_name(&account).as_deref(), Some("Hossam"));
        assert_eq!(account.identities.len(), 2);
    }

    #[test]
    fn the_account_page_saves_the_name_aliases_and_signatures() {
        let service = Service::start(&Mode::Demo).unwrap();
        let first = service.accounts()[0].clone();
        service
            .runtime
            .block_on(service.set_sender_name(first.id, " Hossam Ahmed "))
            .unwrap();
        service
            .runtime
            .block_on(service.save_identity(first.id, "help@example.com", "Support"))
            .unwrap();
        service
            .runtime
            .block_on(service.save_signature(
                first.id,
                "help@example.com",
                Signature {
                    html: "<p>Support team</p>".into(),
                    for_new: false,
                    for_replies: true,
                    above_quote: true,
                },
            ))
            .unwrap();
        assert!(matches!(
            service
                .runtime
                .block_on(service.save_identity(first.id, "nobody", "")),
            Err(Error::Invalid(_))
        ));

        let stored = service
            .runtime
            .block_on(service.engine.read(|s| s.accounts()))
            .unwrap()
            .into_iter()
            .find(|a| a.id == first.id)
            .unwrap();
        assert_eq!(stored.settings["demo"], true, "other preferences stay");
        assert_eq!(
            sender::from(&stored, Some("HELP@example.com"))
                .name
                .as_deref(),
            Some("Support")
        );
        assert_eq!(
            sender::from(&stored, None).name.as_deref(),
            Some("Hossam Ahmed")
        );
        assert!(
            !sender::signature(&stored, "help@example.com")
                .unwrap()
                .for_new
        );

        service
            .runtime
            .block_on(service.remove_identity(first.id, "help@example.com"))
            .unwrap();
        let account = service.account(first.id).unwrap();
        assert!(account.identities.is_empty());
        assert!(sender::signature(&account, "help@example.com").is_none());
    }
}
