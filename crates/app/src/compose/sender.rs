//! Who a composition is from: an Account's own address and its aliases (identities), the name
//! people see next to each, and each one's signature. The Account keeps them: the aliases with
//! their names in `identities`; the name of its own address (`sender_name`) and the signatures
//! (`signatures`, by lowercase address) in `settings`, because they are preferences.

use hyperbox_core::contract::model::{Account, Address, Identity, MessageMeta};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::rich::Rich;
use super::valid_address;

/// `settings` key: the name shown with the Account's own address.
pub const SENDER_NAME: &str = "sender_name";
/// `settings` key: `{ "<lowercase address>": Signature }`.
pub const SIGNATURES: &str = "signatures";

/// A from-address's signature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Signature {
    /// The composer editor's HTML (`RichTextFormatter.html`).
    pub html: String,
    #[serde(default = "yes")]
    pub for_new: bool,
    #[serde(default = "yes")]
    pub for_replies: bool,
    /// In a reply or a forward: in the person's text, above the quote (as Gmail's option).
    /// Off: after the quote.
    #[serde(default = "yes")]
    pub above_quote: bool,
}

fn yes() -> bool {
    true
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

fn clean_name(name: &str) -> Option<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
}

/// The name shown with the Account's own address, if one is set.
pub fn sender_name(account: &Account) -> Option<String> {
    account
        .settings
        .get(SENDER_NAME)
        .and_then(Value::as_str)
        .and_then(clean_name)
}

/// Sets (or, when empty, removes) the name of the Account's own address.
pub fn set_sender_name(account: &mut Account, name: &str) {
    let settings = settings_object(account);
    match clean_name(name) {
        Some(name) => settings.insert(SENDER_NAME.into(), Value::String(name)),
        None => settings.remove(SENDER_NAME),
    };
}

fn settings_object(account: &mut Account) -> &mut serde_json::Map<String, Value> {
    if !account.settings.is_object() {
        account.settings = Value::Object(Default::default());
    }
    account.settings.as_object_mut().expect("an object")
}

/// Every address the Account sends from, its own first, each with its name.
pub fn addresses(account: &Account) -> Vec<Address> {
    let own = Address {
        name: sender_name(account),
        email: account.address.clone(),
    };
    std::iter::once(own)
        .chain(account.identities.iter().map(|i| Address {
            name: i.address.name.as_deref().and_then(clean_name),
            email: i.address.email.clone(),
        }))
        .collect()
}

/// The Account's from-address `chosen`, with its name; the Account's own address when `chosen`
/// is none or is not one of its addresses.
pub fn from(account: &Account, chosen: Option<&str>) -> Address {
    let all = addresses(account);
    chosen
        .and_then(|c| all.iter().find(|a| same(&a.email, c)))
        .unwrap_or(&all[0])
        .clone()
}

/// The address a reply or a forward of `original` is from: the one of the Account's addresses
/// the original was sent to (To, then Cc, then Bcc), or the one it was sent from (a message of
/// the person's own), else the Account's own address.
pub fn reply_from(account: &Account, original: &MessageMeta) -> String {
    let all = addresses(account);
    let received = original.to.iter().chain(&original.cc).chain(&original.bcc);
    std::iter::once(&original.from)
        .filter(|a| all.iter().any(|own| same(&own.email, &a.email)))
        .chain(received)
        .find_map(|a| all.iter().find(|own| same(&own.email, &a.email)))
        .unwrap_or(&all[0])
        .email
        .clone()
}

/// The person's own addresses: every Account's address and aliases. They are never recipients
/// of a reply.
pub fn own_addresses(accounts: &[Account]) -> Vec<String> {
    accounts
        .iter()
        .flat_map(|a| addresses(a).into_iter().map(|a| a.email))
        .collect()
}

/// The stored signature of the Account's address `email`, as it is kept (either form).
pub fn stored_signature<'a>(account: &'a Account, email: &str) -> Option<&'a Value> {
    account
        .settings
        .get(SIGNATURES)?
        .get(email.trim().to_lowercase())
}

/// The signature of the Account's address `email`, if it has one. A designed signature (the
/// signature window's form, `"v": 2`, docs/adr/0025) gives the mail HTML the window saved with
/// it (`mail`), so the composer keeps working with every signature until it shows designs.
pub fn signature(account: &Account, email: &str) -> Option<Signature> {
    let value = stored_signature(account, email)?;
    let signature = if value.get("v").is_some() {
        let flag = |key: &str| value.get(key).and_then(Value::as_bool).unwrap_or(true);
        Signature {
            html: value.get(MAIL_HTML)?.as_str()?.to_owned(),
            for_new: flag("forNew"),
            for_replies: flag("forReplies"),
            above_quote: flag("aboveQuote"),
        }
    } else {
        serde_json::from_value::<Signature>(value.clone()).ok()?
    };
    Some(signature).filter(|s| !Rich::parse(&s.html).text().trim().is_empty())
}

/// The key of a designed signature's mail HTML, next to its stored form.
pub const MAIL_HTML: &str = "mail";

/// Sets the designed signature of `email`: its stored form with its mail HTML. `Err` holds a
/// message for people.
pub fn set_designed_signature(
    account: &mut Account,
    email: &str,
    stored: Value,
) -> Result<(), String> {
    if !addresses(account).iter().any(|a| same(&a.email, email)) {
        return Err("This address is not in the account.".into());
    }
    if !stored.is_object() || stored.get("v").is_none() {
        return Err("Could not read the signature.".into());
    }
    let key = email.trim().to_lowercase();
    let settings = settings_object(account);
    let list = settings
        .entry(SIGNATURES)
        .or_insert_with(|| Value::Object(Default::default()));
    if !list.is_object() {
        *list = Value::Object(Default::default());
    }
    list.as_object_mut().expect("an object").insert(key, stored);
    Ok(())
}

/// Sets the signature of `email`; an empty one removes it. `Err` holds a message for people.
pub fn set_signature(
    account: &mut Account,
    email: &str,
    signature: Signature,
) -> Result<(), String> {
    if !addresses(account).iter().any(|a| same(&a.email, email)) {
        return Err("This address is not in the account.".into());
    }
    let key = email.trim().to_lowercase();
    let rich = Rich::parse(&signature.html);
    let settings = settings_object(account);
    let list = settings
        .entry(SIGNATURES)
        .or_insert_with(|| Value::Object(Default::default()));
    if !list.is_object() {
        *list = Value::Object(Default::default());
    }
    let list = list.as_object_mut().expect("an object");
    if rich.text().trim().is_empty() {
        list.remove(&key);
    } else {
        let signature = Signature {
            html: rich.editor_html(),
            ..signature
        };
        list.insert(
            key,
            serde_json::to_value(signature).map_err(|e| e.to_string())?,
        );
    }
    Ok(())
}

/// Adds the alias `email` with `name`, or renames it when the Account has it. `Err` holds a
/// message for people.
pub fn save_identity(account: &mut Account, email: &str, name: &str) -> Result<(), String> {
    let email = email.trim();
    if !valid_address(email) {
        return Err(format!("“{email}” is not a valid address."));
    }
    if same(email, &account.address) {
        return Err("This is the account’s own address.".into());
    }
    let name = clean_name(name);
    match account
        .identities
        .iter_mut()
        .find(|i| same(&i.address.email, email))
    {
        Some(identity) => identity.address.name = name,
        None => account.identities.push(Identity {
            address: Address {
                name,
                email: email.to_owned(),
            },
        }),
    }
    Ok(())
}

/// Removes the alias `email` and its signature.
pub fn remove_identity(account: &mut Account, email: &str) {
    account
        .identities
        .retain(|i| !same(&i.address.email, email));
    if let Some(list) = settings_object(account)
        .get_mut(SIGNATURES)
        .and_then(Value::as_object_mut)
    {
        list.remove(&email.trim().to_lowercase());
    }
}

/// The addresses as the composer's From and the account page show them: `[{ address, name,
/// own, signature: { html, text, forNew, forReplies, aboveQuote } | null }]`, the Account's
/// own address first.
pub fn view(account: &Account) -> Value {
    addresses(account)
        .into_iter()
        .enumerate()
        .map(|(n, a)| {
            let signature = signature(account, &a.email).map(|s| {
                serde_json::json!({
                    "html": s.html,
                    "text": Rich::parse(&s.html).text().trim_end(),
                    "forNew": s.for_new,
                    "forReplies": s.for_replies,
                    "aboveQuote": s.above_quote,
                })
            });
            serde_json::json!({
                "address": a.email,
                "name": a.name.unwrap_or_default(),
                "own": n == 0,
                "signature": signature,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperbox_core::contract::model::{AccountId, Flags, MessageId};
    use serde_json::json;

    fn account() -> Account {
        let mut account = hyperbox_demo::demo_accounts().remove(0);
        account.address = "me@example.com".into();
        account.settings = json!({ "sync_days": 30 });
        account.identities = vec![Identity {
            address: Address {
                name: Some("Support".into()),
                email: "Help@Example.com".into(),
            },
        }];
        account
    }

    fn to(email: &str) -> Address {
        Address {
            name: None,
            email: email.into(),
        }
    }

    fn meta(from: &str, to_list: &[&str], cc: &[&str]) -> MessageMeta {
        MessageMeta {
            id: MessageId(1),
            account: AccountId(1),
            remote_id: "r".into(),
            message_id: None,
            in_reply_to: None,
            references: vec![],
            provider_thread: None,
            subject: "Plans".into(),
            from: to(from),
            reply_to: vec![],
            to: to_list.iter().map(|e| to(e)).collect(),
            cc: cc.iter().map(|e| to(e)).collect(),
            bcc: vec![],
            date: 0,
            snippet: String::new(),
            flags: Flags::default(),
            folders: vec![],
            attachments: vec![],
            automated: false,
            list_post: None,
            size: 0,
        }
    }

    #[test]
    fn the_name_is_kept_in_the_settings_and_never_the_account_label() {
        let mut a = account();
        a.name = "Work".into();
        assert_eq!(from(&a, None).name, None);
        set_sender_name(&mut a, "  Hossam   Ahmed ");
        assert_eq!(a.settings["sync_days"], 30, "other preferences stay");
        assert_eq!(
            from(&a, None),
            Address {
                name: Some("Hossam Ahmed".into()),
                email: "me@example.com".into()
            }
        );
        set_sender_name(&mut a, "  ");
        assert!(a.settings.get(SENDER_NAME).is_none());
    }

    #[test]
    fn a_chosen_alias_sends_with_its_own_name_and_a_foreign_address_does_not() {
        let mut a = account();
        set_sender_name(&mut a, "Hossam");
        let alias = from(&a, Some("help@EXAMPLE.com"));
        assert_eq!(alias.email, "Help@Example.com");
        assert_eq!(alias.name.as_deref(), Some("Support"));
        assert_eq!(
            from(&a, Some("stranger@example.net")).email,
            "me@example.com"
        );
        assert_eq!(from(&a, Some("")).email, "me@example.com");
    }

    #[test]
    fn a_reply_is_from_the_address_the_original_was_sent_to() {
        let a = account();
        assert_eq!(
            reply_from(&a, &meta("lina@example.org", &["HELP@example.com"], &[])),
            "Help@Example.com"
        );
        assert_eq!(
            reply_from(
                &a,
                &meta(
                    "lina@example.org",
                    &["team@example.org"],
                    &["help@example.com"]
                )
            ),
            "Help@Example.com",
            "Cc counts"
        );
        assert_eq!(
            reply_from(
                &a,
                &meta(
                    "lina@example.org",
                    &["me@example.com", "help@example.com"],
                    &[]
                )
            ),
            "me@example.com",
            "the first match in To wins"
        );
        assert_eq!(
            reply_from(&a, &meta("help@example.com", &["lina@example.org"], &[])),
            "Help@Example.com",
            "a message of the person's own is answered from the same address"
        );
        assert_eq!(
            reply_from(&a, &meta("lina@example.org", &["list@example.org"], &[])),
            "me@example.com",
            "a list post: the account's address"
        );
    }

    #[test]
    fn own_addresses_hold_every_alias() {
        let own = own_addresses(&[account()]);
        assert_eq!(own, ["me@example.com", "Help@Example.com"]);
    }

    #[test]
    fn aliases_are_added_renamed_and_removed_with_their_signature() {
        let mut a = account();
        assert!(save_identity(&mut a, "not an address", "x").is_err());
        assert!(save_identity(&mut a, "ME@example.com", "x").is_err());
        save_identity(&mut a, "sales@example.com", " Sales ").unwrap();
        save_identity(&mut a, "HELP@example.com", "").unwrap();
        let names: Vec<_> = addresses(&a)
            .into_iter()
            .map(|a| (a.email, a.name))
            .collect();
        assert_eq!(
            names,
            [
                ("me@example.com".into(), None),
                ("Help@Example.com".into(), None),
                ("sales@example.com".into(), Some("Sales".into())),
            ]
        );
        let signature = Signature {
            html: "<p>Sales team</p>".into(),
            for_new: true,
            for_replies: false,
            above_quote: true,
        };
        set_signature(&mut a, "Sales@example.com", signature).unwrap();
        assert!(signature_of(&a, "sales@example.com").is_some());
        remove_identity(&mut a, "SALES@example.com");
        assert_eq!(a.identities.len(), 1);
        assert!(signature_of(&a, "sales@example.com").is_none());
        assert!(a.settings[SIGNATURES].as_object().unwrap().is_empty());
    }

    fn signature_of(a: &Account, email: &str) -> Option<Signature> {
        signature(a, email)
    }

    #[test]
    fn a_signature_keeps_only_the_editor_formats_and_an_empty_one_is_removed() {
        let mut a = account();
        let html = "<div style=\"color:red\"><b>Hossam</b><script>x()</script></div>";
        set_signature(
            &mut a,
            "me@example.com",
            Signature {
                html: html.into(),
                for_new: true,
                for_replies: true,
                above_quote: true,
            },
        )
        .unwrap();
        let saved = signature(&a, "ME@example.com").unwrap();
        assert!(saved.html.contains("<b>Hossam</b>"), "{}", saved.html);
        assert!(!saved.html.contains("script") && !saved.html.contains("color"));
        let empty = Signature {
            html: "<p><br></p>".into(),
            ..saved
        };
        set_signature(&mut a, "me@example.com", empty.clone()).unwrap();
        assert!(signature(&a, "me@example.com").is_none());
        assert!(set_signature(&mut a, "other@example.org", empty).is_err());
    }

    #[test]
    fn the_view_lists_the_own_address_first_with_each_signature() {
        let mut a = account();
        set_sender_name(&mut a, "Hossam");
        set_signature(
            &mut a,
            "help@example.com",
            Signature {
                html: "<p>Support team</p>".into(),
                for_new: false,
                for_replies: true,
                above_quote: false,
            },
        )
        .unwrap();
        let view = view(&a);
        assert_eq!(view[0]["address"], "me@example.com");
        assert_eq!(view[0]["name"], "Hossam");
        assert_eq!(view[0]["own"], true);
        assert!(view[0]["signature"].is_null());
        assert_eq!(view[1]["signature"]["text"], "Support team");
        assert_eq!(view[1]["signature"]["forNew"], false);
        assert_eq!(view[1]["signature"]["aboveQuote"], false);
    }

    #[test]
    fn a_designed_signature_gives_its_mail_html_to_the_composer() {
        let mut a = account();
        let stored = json!({
            "v": 2, "design": "side", "fields": { "name": "Lina" },
            "forReplies": false, "mail": "<table><tr><td>Lina Haddad</td></tr></table>"
        });
        assert!(set_designed_signature(&mut a, "nobody@example.com", stored.clone()).is_err());
        set_designed_signature(&mut a, "ME@example.com", stored).unwrap();
        let s = signature(&a, "me@example.com").expect("a signature");
        assert!(s.html.contains("Lina Haddad"));
        assert!(s.for_new && !s.for_replies && s.above_quote);
        assert_eq!(
            stored_signature(&a, "me@example.com").unwrap()["design"],
            "side"
        );
        // The first form still reads as before.
        set_signature(
            &mut a,
            "help@example.com",
            Signature {
                html: "<p>Support</p>".into(),
                for_new: true,
                for_replies: true,
                above_quote: false,
            },
        )
        .unwrap();
        assert!(!signature(&a, "help@example.com").unwrap().above_quote);
    }
}
