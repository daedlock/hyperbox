use super::*;
use hyperbox_core::contract::model::Draft;
use hyperbox_sync::OutboxState;

fn alias(id: i64, name: &str) -> Alias {
    Alias {
        id,
        address: format!("{name}@alias.example"),
        note: format!("note {id}"),
        enabled: true,
        used: false,
        last_used: None,
    }
}

fn provider(address: &str) -> Identity {
    Identity {
        address: Address {
            name: Some("Support".into()),
            email: address.into(),
        },
        hosted: None,
    }
}

fn addresses(account: &Account) -> Vec<&str> {
    let all = account.identities.iter();
    all.map(|i| i.address.email.as_str()).collect()
}

#[test]
fn the_services_list_replaces_only_its_own_aliases() {
    let mut account = hyperbox_demo::demo_accounts().remove(0);
    account.identities = vec![provider("help@example.com")];
    put_all(&mut account, &[alias(2, "b.two"), alias(1, "a.one")]);
    let expected = [
        "help@example.com",
        "b.two@alias.example",
        "a.one@alias.example",
    ];
    assert_eq!(addresses(&account), expected);

    // Renamed, one gone, one new; another computer did it.
    put_all(&mut account, &[alias(3, "c.three"), alias(1, "one.new")]);
    let expected = [
        "help@example.com",
        "c.three@alias.example",
        "one.new@alias.example",
    ];
    assert_eq!(addresses(&account), expected);
    let renamed = account.identities[2].hosted.as_ref().unwrap();
    assert_eq!(renamed.former, ["a.one@alias.example"]);
    // The composer still finds it by the name a draft has.
    let from = crate::compose::sender::from(&account, Some("a.one@alias.example"));
    assert_eq!(from.email, "one.new@alias.example");
}

#[test]
fn a_deleted_alias_stays_an_address_of_the_person_until_it_is_back() {
    let mut account = hyperbox_demo::demo_accounts().remove(0);
    let mut change = |aliases: &[Alias]| {
        let before = account.identities.clone();
        put_all(&mut account, aliases);
        remember_deleted(&mut account, &before);
        sender::deleted_aliases(&account)
    };
    let (one, two) = (alias(1, "A.one"), alias(2, "b.two"));
    assert!(change(&[two.clone(), one.clone()]).is_empty());
    // Another computer deleted it: the next look at the list shows that.
    assert_eq!(
        change(std::slice::from_ref(&two)),
        ["a.one@alias.example"],
        "gone"
    );
    assert!(change(&[alias(2, "b.three"), one]).is_empty(), "back");
    assert_eq!(change(&[]).len(), 2, "with the name it had last");
}

/// Waits for the setup to be at `step`.
async fn reaches(s: &Service, id: AccountId, step: Step) -> View {
    let mut snapshots = s.aliases.watch();
    let at = snapshots.wait_for(|s| s.accounts.get(&id.0).is_some_and(|v| v.step == step));
    let at = tokio::time::timeout(Duration::from_secs(20), at).await;
    at.unwrap_or_else(|_| panic!("the setup never got to {step:?}"))
        .unwrap()
        .accounts[&id.0]
        .clone()
}

/// The whole first setup in the demo service: mail waits for the alias, and leaves through it.
#[test]
fn the_first_alias_checks_the_inbox_and_then_sends_the_mail_that_waited() {
    let s = service();
    s.runtime.block_on(async {
        let id = s.accounts().iter().map(|a| a.id).max().unwrap();
        // The code mail waits until the test saw the check: a slow machine would miss it.
        s.aliases.use_demo("slow");
        s.begin_alias(id, "City Flats").await.unwrap();
        let account = s.account(id).unwrap();
        let (address, note) = planned(&account).expect("the account has it at once");
        assert_eq!(note, "City Flats");
        let draft = Draft {
            from: Some(crate::compose::sender::sending_from(
                &account,
                Some(&address),
            )),
            to: vec![Address {
                name: None,
                email: "rentals@example.com".into(),
            }],
            subject: "The flat".into(),
            text: "Is it free?".into(),
            ..Draft::default()
        };
        let mut events = s.engine.events();
        let sent = s.engine.send_watched(
            id,
            draft,
            None,
            None,
            Default::default(),
            Some(Duration::ZERO),
        );
        let row = sent.await.unwrap();

        reaches(s, id, Step::Check).await;
        s.aliases.use_demo("fast");
        let view = reaches(s, id, Step::Ready).await;
        assert!(view.ready);
        let made = s.account(id).unwrap();
        let hosted = made.identities[0].hosted.clone().unwrap();
        assert!(hosted.service_id.is_some() && planned(&made).is_none());
        loop {
            let event = tokio::time::timeout(Duration::from_secs(10), events.recv()).await;
            if let Event::Outbox { id, state, .. } = event.expect("it leaves").unwrap()
                && id == row
            {
                assert!(!matches!(state, OutboxState::Failed(_)), "{state:?}");
                if state == OutboxState::Sent {
                    break;
                }
            }
        }

        // The next one is one call, and Undo takes it back.
        let second = s.make_alias(id, None, "").await.unwrap();
        s.remove_alias(id, second.id).await.unwrap();
        assert_eq!(
            s.account(id).unwrap().identities.len(),
            made.identities.len()
        );

        // The first is used now: it can go too, and Undo brings it back as it was.
        let first = hosted.service_id.unwrap();
        s.switch_alias(id, first, true).await.unwrap();
        let before = s.account(id).unwrap();
        s.remove_alias(id, first).await.unwrap();
        s.remove_alias(id, first).await.unwrap();
        let gone = s.account(id).unwrap();
        assert_eq!(gone.identities.len(), before.identities.len() - 1);
        let from = sender::sending_from(&gone, Some(&view.address));
        assert_eq!(from.email, view.address, "never the real address instead");
        s.restore_alias(id, first).await.unwrap();
        assert_eq!(s.account(id).unwrap().identities, before.identities);

        // Its name stays.
        let refused = s.rename_alias(id, first, "other.name").await;
        assert_eq!(refused.unwrap_err(), Failure::Refused(Refusal::AliasUsed));
        let off = s.switch_alias(id, first, false).await.unwrap();
        assert!(!off.enabled);
    });
}

/// An account from a Hyperbox file sends through the service at once, not only after the next
/// start: its mail would show the real address to the other person.
#[test]
fn an_imported_account_sends_from_an_alias_through_the_service() {
    use hyperbox_conformance::imap::{FakeImap, PASSWORD, USER};
    use hyperbox_conformance::servers::Mode;
    use hyperbox_conformance::smtp::FakeSmtp;
    use hyperbox_core::contract::model::{Endpoint, MailBackend, Security, Smtp, SubmitBackend};
    use hyperbox_migrate::file::{Holder, SignIn};

    let dir = tempfile::tempdir().unwrap();
    let mut s = crate::service::tests::real_service(
        dir.path(),
        Arc::new(hyperbox_auth::MemorySecrets::new()),
    );
    let demo = Arc::new(DemoService::with_aliases(vec![alias(1, "city.flats")]));
    s.aliases = Aliases::with(demo, None);
    s.runtime.block_on(async {
        let tls = hyperbox_conformance::tls::localhost();
        let imap = FakeImap::start(Mode::StartTls, &tls, &[]).await;
        imap.lock().add_mailbox("INBOX", &[], 101);
        let smtp = FakeSmtp::start(Mode::StartTls, &tls).await;
        let endpoint = |port| Endpoint {
            host: "127.0.0.1".into(),
            port,
            security: Security::StartTls,
            user: USER.into(),
        };
        let mut imported = crate::service::tests::imap_account();
        imported.mail.backend = MailBackend::Imap(endpoint(imap.address.port()));
        imported.submit.backend = SubmitBackend::Smtp(Smtp {
            endpoint: endpoint(smtp.address.port()),
            saves_sent: true,
        });
        let row = crate::migrate::file::accounts::row(&imported, true);
        let sign_in = SignIn {
            holder: Holder::Account(row.key),
            kind: "password".into(),
            secret: PASSWORD.into(),
        };
        let id = s.join_account(&row, &[sign_in]).await.unwrap().id();
        s.aliases
            .set_key(id, hyperbox_aliases::demo::KEY.to_owned());
        s.change_aliases(id, |a| put_all(a, &[alias(1, "city.flats")]))
            .await
            .unwrap();
        let person = |email: &str| Address {
            name: None,
            email: email.into(),
        };
        let draft = Draft {
            from: Some(person("city.flats@alias.example")),
            to: vec![person("rentals@example.com")],
            subject: "The flat".into(),
            text: "Is it free?".into(),
            ..Draft::default()
        };
        let queued = s.engine.send(id, draft, None, None).await.unwrap();
        s.engine.send_now(queued).await.unwrap();
        let left = async {
            loop {
                if let Some(mail) = smtp.lock().delivered.first() {
                    return mail.clone();
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        let mail = tokio::time::timeout(Duration::from_secs(20), left)
            .await
            .expect("the mail leaves");
        assert_eq!(mail.to.len(), 1);
        assert!(mail.to[0].ends_with("@alias.example"), "{:?}", mail.to);
        let text = String::from_utf8_lossy(&mail.data);
        assert!(!text.contains("rentals@example.com"), "{text}");
        s.engine.shutdown().await;
    });
}
