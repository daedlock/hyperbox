//! The update and the removal of a mailbox in use: the work behind the calls of the module doc, and
//! its answers.

use hyperbox_cloudflare::{
    Cloudflare, Mailbox, PlannedRemoval, PlannedUpdate, Removal, RemovalProgress, RemovalStep,
    Stopped, UpdatePlan, UpdateProgress, UpdateStep, Updated,
};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::{Account, AccountId};
use serde_json::{Value, json};

use super::{changed, failed, reason_json, step_name};
use crate::mailbox_updates;
use crate::service::Service;

/// What a plan showed, for the call that does it.
#[derive(Clone)]
pub(super) enum Change {
    Update(Box<UpdatePlan>),
    Removal(Box<Removal>),
}

/// The answer to a plan, with the change when there is one to do.
pub(super) type Found = (Value, Option<Change>);

/// The account on this computer that has `address`, with the session of its mailbox. An account of
/// another provider is no mailbox, and nothing here touches it.
fn account_of(service: &Service, address: &str) -> Option<(Account, String)> {
    let account = service.account_with_address(address)?;
    let session = mailbox_updates::session(&account)?.to_owned();
    Some((account, session))
}

fn keyring(error: Error) -> Value {
    log::warn!("the password of the mailbox was not read: {error}");
    json!({ "ok": false, "kind": "keyring" })
}

/// The `kind` of a plan that was not made: the domain is not in the accounts of the token.
fn not_planned(reason: &hyperbox_cloudflare::Reason) -> Value {
    match reason {
        hyperbox_cloudflare::Reason::Failed(Error::NotFound(_)) => {
            json!({ "ok": false, "kind": "no_domain" })
        }
        reason => reason_json(reason),
    }
}

fn found(state: &str, address: &str, page: Option<String>) -> Value {
    json!({ "ok": true, "state": state, "address": address, "page": page })
}

/// The `updatePlanned` answer.
pub(super) async fn plan_update(
    service: &Service,
    client: Option<&Cloudflare>,
    address: &str,
) -> Found {
    let look = async {
        let client = client.ok_or_else(failed)?;
        let (account, session) = account_of(service, address).ok_or_else(failed)?;
        let address = account.address.as_str();
        let password = service.password(account.id).await.map_err(keyring)?;
        let Some(password) = password else {
            return Ok((found("not_answering", address, None), None));
        };
        let mailbox = Mailbox {
            address: address.to_owned(),
            session,
            password,
            version: None,
        };
        let planned = client.plan_update(&mailbox).await;
        let planned = planned.map_err(|reason| not_planned(&reason))?;
        let page = planned.page();
        let state = match planned {
            PlannedUpdate::Update(plan) => {
                let json = json!({
                    "ok": true, "state": "update", "address": address,
                    "account": plan.account, "now": plan.now, "then": plan.then,
                });
                return Ok((json, Some(Change::Update(plan))));
            }
            PlannedUpdate::UpToDate { version } => {
                // Another computer did it.
                mailbox_updates::look(account.id);
                let mut json = found("up_to_date", address, None);
                json["version"] = json!(version);
                return Ok((json, None));
            }
            PlannedUpdate::NoMailbox => "no_mailbox",
            PlannedUpdate::OtherMailbox => "other_mailbox",
            PlannedUpdate::NotOurs => "not_ours",
            PlannedUpdate::Unfinished => "unfinished",
            PlannedUpdate::Removing => "removing",
            PlannedUpdate::NotAnswering => "not_answering",
            PlannedUpdate::TwoVersions => "two_versions",
        };
        Ok((found(state, address, page), None))
    };
    look.await.unwrap_or_else(|json| (json, None))
}

/// The `updated` answer.
pub(super) async fn update(
    service: &Service,
    client: Option<&Cloudflare>,
    change: Option<Change>,
    progress: &UpdateProgress<'_>,
) -> Value {
    let work = async {
        let (Some(client), Some(Change::Update(plan))) = (client, change) else {
            return Err(changed());
        };
        let (account, _) = account_of(service, &plan.address)
            .filter(|(_, session)| *session == plan.session)
            .ok_or_else(changed)?;
        let password = service.password(account.id).await.map_err(keyring)?;
        let password = password.ok_or_else(changed)?;
        let done = client.update(&plan, &password, progress).await;
        mailbox_updates::look(account.id);
        match done.map_err(|stopped| why("update", &stopped))? {
            Updated::Done { version } => {
                // The mailbox works, also when this fails: Hyperbox does it with the next look.
                let calendar = service.connect_mailbox_calendar(account.id, version);
                if let Err(e) = calendar.await {
                    log::warn!("the calendar of a mailbox was not connected: {e}");
                }
                Ok(json!({ "ok": true, "state": "done", "version": version }))
            }
            Updated::WentBack => {
                log::warn!("the new version of a mailbox did not work: the one before runs again");
                Ok(json!({ "ok": true, "state": "went_back", "version": plan.now }))
            }
        }
    };
    work.await.unwrap_or_else(|json| json)
}

/// The `removalPlanned` answer.
pub(super) async fn plan_removal(
    service: &Service,
    client: Option<&Cloudflare>,
    address: &str,
) -> Found {
    let look = async {
        let client = client.ok_or_else(failed)?;
        let here = account_of(service, address);
        // Without it Hyperbox counts the messages in another way.
        let sign_in = match &here {
            Some((account, session)) => {
                let password = service.password(account.id).await.ok().flatten();
                password.map(|password| Mailbox {
                    address: account.address.clone(),
                    session: session.clone(),
                    password,
                    version: None,
                })
            }
            None => None,
        };
        let planned = client.plan_removal(address, sign_in.as_ref()).await;
        let planned = planned.map_err(|reason| not_planned(&reason))?;
        let page = planned.page();
        let plan = match planned {
            PlannedRemoval::Removal(plan) => plan,
            PlannedRemoval::NoMailbox => return Ok((found("no_mailbox", address, None), None)),
            PlannedRemoval::NotOurs => return Ok((found("not_ours", address, page), None)),
        };
        if here
            .as_ref()
            .is_some_and(|(_, session)| !plan.is_of(session))
        {
            return Ok((found("other_mailbox", address, None), None));
        }
        let mut json = json!(plan);
        json["ok"] = json!(true);
        json["state"] = json!("removal");
        for (blocker, json) in plan
            .blockers
            .iter()
            .zip(json["blockers"].as_array_mut().into_iter().flatten())
        {
            json["page"] = json!(blocker.page());
        }
        json["here"] = json!(here.is_some());
        json["unsent"] = json!(match &here {
            Some((account, _)) => unsent(service, account.id).await,
            None => 0,
        });
        Ok((json, Some(Change::Removal(plan))))
    };
    look.await.unwrap_or_else(|json| (json, None))
}

/// The messages of the account in the Outbox: they go with it.
async fn unsent(service: &Service, account: AccountId) -> usize {
    let items = service.engine.outbox().await.unwrap_or_else(|e| {
        log::warn!("the outbox did not load: {e}");
        Vec::new()
    });
    items.iter().filter(|item| item.account == account).count()
}

/// The `removed` answer.
pub(super) async fn remove(
    service: &'static Service,
    client: Option<&Cloudflare>,
    change: Option<Change>,
    dmarc_too: bool,
    progress: &RemovalProgress<'_>,
) -> Value {
    let work = async {
        let (Some(client), Some(Change::Removal(plan))) = (client, change) else {
            return Err(changed());
        };
        let here = account_of(service, &plan.address);
        if here
            .as_ref()
            .is_some_and(|(_, session)| !plan.is_of(session))
        {
            return Err(changed());
        }
        // The password changes on the way: the account would ask for a new sign-in.
        let paused = match &here {
            Some((account, _)) => Some(Paused::new(service, account.id).await),
            None => None,
        };
        let id = here.as_ref().map(|(account, _)| account.id);
        let hear = |step, left| {
            // The mark on Cloudflare is there now. From here on the account's page says it, also
            // when this stops or the app closes.
            if step == RemovalStep::Rule
                && let Some(id) = id
            {
                service.spawn(async move {
                    if let Err(e) = service.set_mailbox_ending(id, true).await {
                        log::warn!("the end of a mailbox was not saved: {e}");
                    }
                });
            }
            progress(step, left);
        };
        let done = client.remove(&plan, dmarc_too, &hear).await;
        done.map_err(|stopped| why("removal", &stopped))?;
        if let Some((account, _)) = &here {
            service.remove_account(account.id).await.map_err(|e| {
                log::error!("the account of a mailbox that is gone was not removed: {e}");
                json!({ "ok": false, "kind": "account" })
            })?;
        }
        drop(paused);
        Ok(json!({ "ok": true, "account": here.is_some() }))
    };
    work.await.unwrap_or_else(|json| json)
}

fn why<S: serde::Serialize>(what: &str, stopped: &Stopped<S>) -> Value {
    let step = step_name(&stopped.step);
    log::warn!(
        "the {what} of a mailbox stopped in the step {step}: {:?}",
        stopped.reason
    );
    let mut json = reason_json(&stopped.reason);
    json["step"] = json!(step);
    json
}

/// The account does not sync while this lives, also when the task that has it ends early.
struct Paused {
    service: &'static Service,
    account: AccountId,
    ran: bool,
}

impl Paused {
    async fn new(service: &'static Service, account: AccountId) -> Self {
        Self {
            ran: service.pause_sync(account).await,
            service,
            account,
        }
    }
}

impl Drop for Paused {
    fn drop(&mut self) {
        // A removed account is not there any more, and does not start.
        if self.ran {
            self.service.resume_sync(self.account);
        }
    }
}

/// A stop from here on would leave a version that nobody saw working.
pub(super) fn must_end(step: UpdateStep) -> bool {
    step != UpdateStep::Check
}

/// The removal changed something: it goes on when its page goes.
pub(super) fn began(step: RemovalStep) -> bool {
    step != RemovalStep::Check
}
