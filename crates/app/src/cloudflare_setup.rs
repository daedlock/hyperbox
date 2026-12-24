//! `CloudflareSetup` (QML type): makes a mailbox in the person's own Cloudflare account
//! (docs/adr/0031) and adds it as an account of Hyperbox. It also updates and deletes a mailbox
//! (`upkeep.rs`). The work is in `hyperbox-cloudflare`; here are its calls, its answers as kinds,
//! and the save. QML has all the words.
//!
//! Each page has its own `CloudflareSetup`: Settings and the mail can each have an "Add account"
//! open, and neither ends the calls of the other or hears its answers.
//!
//! The API token comes from QML once and stays here until the mailbox is ready, updated or deleted,
//! or the flow is left. The password of the mailbox goes from the set-up to the keyring. Neither goes to QML, a
//! log or an error text.
//!
//! # The flow
//! | Call | Answer | Then |
//! | --- | --- | --- |
//! | `tokenPage()` | returns a URL | the token step |
//! | `signIn(token)` | `signedIn` | the domains for the address step |
//! | `plan(address)` | `planned` | the plan, or the mailbox that exists |
//! | `setUp()` | `stepStarted` for each step, then `opened` | the save, by itself |
//! | `openMailbox(password)` | `opened` | the save, by itself |
//! | `newPassword()` | `opened` | the save, by itself |
//! | after `opened` with `ok: true` | `saved` | the flow goes on as after `AccountSetup.saved` |
//! | `saveAgain()` | `saved` | after a `saved` with `ok: false` |
//! | `planUpdate(address)` | `updatePlanned` | what the update changes |
//! | `update()` | `stepStarted` for each step, then `updated` | the end |
//! | `planRemoval(address)` | `removalPlanned` | what goes, and what stays |
//! | `remove(dmarcToo)` | `stepStarted` for each step, `mailLeft`, then `removed` | the end |
//! | `stop()`, `leave()` | none | see below |
//!
//! - One call runs at a time. A new call ends the one that runs, and only the last call answers.
//!   Each answer comes on the GUI thread, after the call returned.
//! - `stop()` ends the call that runs, and its answer never comes. The token stays, so `plan` can
//!   follow. A set-up that was stopped goes on from a new plan (`resumes`). After a stop of
//!   `newPassword()` the old password can be gone already, and nobody has the new one: the page
//!   must say so, and `newPassword()` is the way in.
//! - `stop()` returns false and does nothing when a stop would lose the password: from the step
//!   `finish` of a set-up on, and from `opened` with `ok: true` until `saved`. The same in an update
//!   from the step `upload` on: only Hyperbox can go back when the new version does not work. The
//!   answers come. A removal that was stopped goes on from a new plan (`resumes`).
//! - From `opened` with `ok: true` until `saved`, the only call is `leave()`.
//! - `leave()` ends the flow: no answer comes any more, and nothing of it stays here. Call it each
//!   time that the person leaves this way of adding an account, and when the page goes. What holds
//!   a password that nobody else has goes on by itself, and the account is then there: a set-up in
//!   its step `finish`, `newPassword()`, and a save. A save that failed gets one more try. An update
//!   from its step `upload` on and a removal from its step `mark` on also go on to their end.
//! - After a `saved` with `ok: true`, the token, the plan and the mailbox are gone by themselves. The
//!   same after an `updated` with the state `done` and a `removed` with `ok: true`.
//! - An account does not sync while its mailbox is deleted, and starts again when the removal stops.
//!   From the step `rule` on, `MailService.accountsJson` says `mailboxEnding` for it.
//! - `AccountSetup.needed` can turn false just before `saved` comes, as after a Google sign-in: the
//!   page holds itself open (`keepOpen`) from `opened` on.
//! - In the demo no call goes to the network: each answer is `{ok: false, kind: "failed"}`. A test
//!   that sends an answer by itself calls `stop()` first, so that the demo's own answer does not
//!   come after it.
//!
//! # Values in the JSON
//! **PERMISSION**: `{permission, scope, group, access}`. `permission` is `workers`, `storage`,
//! `sending`, `zone`, `zone_settings`, `dns` or `routing_rules`. `scope` ("Account" or "Zone", the
//! policy of the token that holds it) and `group` ("Email Sending") are Cloudflare's own words, not
//! for translation. `access` is "Edit" or "Read"; Cloudflare's pages say "Edit" or "Write" for the
//! first.
//!
//! **PROBLEM**: `ok: false` and `kind`. Each answer below can have these kinds, and names its own:
//! - `offline`: Cloudflare is not reachable.
//! - `busy`, with `retry_after`: seconds until Cloudflare takes calls again, or null when it did
//!   not say. Cloudflare limits calls, or has a failure.
//! - `refused`: Cloudflare does not know the token (any more). The person makes or pastes a token.
//! - `failed`: anything else. The log has the reason.
//!
//! # `tokenPage()`
//! The URL of Cloudflare's page with a new token filled in: its name and each permission.
//!
//! # `signedIn(json)`
//! - `{ok: true, domains: [{name, account, active}]}`: at least one domain, the active ones first,
//!   then by name, each name once. `account` is the name of its Cloudflare account. A domain with
//!   `active: false` cannot have a mailbox yet. All can be inactive.
//! - A PROBLEM, or:
//!   - `not_token`: the text cannot be a token (empty, a space inside, too long). No call was made.
//!   - `permission`, with `permissions: [PERMISSION]`: what the token does not have, at least one.
//!     A token that can only read looks good here: `opened` then says it.
//!   - `no_domains`: the token opens no domain.
//!
//! After `ok: false` there is no token here: the next call is `signIn` again.
//!
//! # `planned(json)`
//! - `{ok: true, state: "set_up", address, domain, account, resumes, parts, records, blockers,
//!   warnings}`:
//!   - `address` is in lower case, without spaces at its ends. `account` is the name of the
//!     Cloudflare account.
//!   - `resumes`: an earlier set-up stopped part-way, and this one goes on from there.
//!   - `parts`: `[{part, exists, name}]`; the set-up makes each one with `exists: false`. `part` is
//!     `workers_dev` (the account's name on workers.dev), `bucket` (R2, the mail), `worker` (it
//!     receives, stores and sends), `sending` (Email Sending for the domain), `routing` (Email
//!     Routing for the domain), `rule` (the mail of the address goes to the mailbox) or `discovery`
//!     (the DNS record with which mail apps find the mailbox; not in the list when the domain has
//!     another one, which stays). Only the first three have `name`. Empty when a blocker is
//!     `permission` or `domain_not_active`.
//!   - `records`: `[{kind, name, content, priority}]`, each DNS record that is added. `kind` is
//!     "MX", "TXT", "SRV" and so on; `priority` is a number for MX and SRV, else null. The value to
//!     show is `priority` (when there is one), a space, and `content`.
//!   - `blockers`: `[{blocker, page, …}]`; with one or more, `setUp()` cannot run. `page` is the
//!     Cloudflare page where the person changes it; then `plan` again. `blocker` is:
//!     - `domain_not_active`: Cloudflare does not answer for the domain's DNS (yet).
//!     - `permission`, with `permission: PERMISSION`: the token does not have it.
//!     - `name_taken`, with `what` (`worker`, `bucket` or `rule`) and `name`: it has the name of
//!       this mailbox and no mark of Hyperbox. It is most likely a part of an earlier mailbox of
//!       this address: the bucket can hold its mail, the Worker its folders.
//!     - `r2_off`: R2 is not on in the account.
//!     - `verified_only`: the account sends only to its own verified addresses. It needs the
//!       Workers Paid plan.
//!     - `other_provider`, with `hosts: [text]`: these mail servers get the mail of the domain.
//!     - `mta_sts`, with `readable`: the MTA-STS policy of the domain does not allow Cloudflare's
//!       mail servers, or (`readable: false`) Hyperbox cannot read it. A sender can keep an old
//!       policy for its `max_age`, which Hyperbox does not see.
//!     - `root_spf`, with `records: [text]`: the domain's SPF records. There must be one, with
//!       `include:_spf.mx.cloudflare.net` in it.
//!     - `address_in_use`: another routing rule has the address.
//!     - `sending_records`, with `codes: [text]`: DNS records are in the way of Email Sending;
//!       Cloudflare's codes for them.
//!     - `removing`: the mailbox of this address is being deleted, and the removal is not at its
//!       end. `planRemoval` goes on with it; after that the address is free.
//!   - `warnings`: `[{warning, …}]`, which the person sees before the yes. `warning` is:
//!     - `other_senders`, with `signs: [text]`: other services seem to send mail of the domain
//!       (their DNS records), so Hyperbox adds a DMARC record that asks for nothing (`p=none`).
//!     - `in_use`: people can have addresses at this domain already (Email Routing is on, or has
//!       rules that are on), so Hyperbox adds the same record.
//!     - `strict_policy`: Cloudflare adds a DMARC record that tells receivers to refuse mail of the
//!       domain that does not come from Cloudflare (`p=reject`).
//!     - `parent_policy`, with `domain`: until now the DMARC policy of that domain counts for this
//!       one; from then on the new record counts.
//!     - `mail_at_address`, with `hosts: [text]`: a server at the domain's own address can get its
//!       mail today; Cloudflare gets it from then on.
//!     - `old_rules`, with `addresses: [text]`: routing rules that work again when Email Routing is
//!       on, to deliver mail or to drop it; `*@example.com` is each address of the domain.
//!     - `catch_all`: the catch-all rule delivers the mail of the address today; the mailbox gets
//!       it from then on.
//! - `{ok: true, state: "complete", address}`: the mailbox is there and works. `openMailbox` with
//!   its password, or `newPassword`.
//! - A PROBLEM, or:
//!   - `duplicate`, with `address`: it is an account in Hyperbox already. No call was made.
//!   - `address`: Cloudflare takes no such address. Before the @ it takes letters, digits, dots
//!     (not at the ends, not two together), hyphens and underscores, at most 64; the whole address
//!     has at most 90 characters. No call was made.
//!   - `no_domain`: the token does not open the domain of the address.
//!
//! # `stepStarted(step)`
//! A step of `setUp()` starts, and the one before it is done. In this order, each one once:
//! `check`, `storage`, `worker`, `answer`, `sending`, `receiving`, `rule`, `discovery`, `test`,
//! `finish`. `check` makes sure that the account is still as the plan says; `answer` waits for the
//! new address of the mailbox; `test` sends a message from the mailbox to itself and is the long
//! one; `finish` marks the mailbox as complete.
//!
//! # `opened(json)`
//! The answer of `setUp`, `openMailbox` and `newPassword`.
//! - `{ok: true}`: the mailbox works, and Hyperbox saves the account now. `saved` is next.
//! - A PROBLEM, or one of the kinds below. After a set-up that started, there is also `step`: where
//!   it stopped.
//!   - `keyring`: the keyring cannot take a password now. Nothing changed; the same call again is
//!     enough.
//!   - `password` (only `openMailbox`): the mailbox does not take this password.
//!   - `changed`: the Cloudflare account is not as the plan says (any more), or
//!     there is no such plan here. Call `plan` and show its answer before the next yes.
//!   - `permission`, with `permissions: [PERMISSION]` (not `openMailbox`): the token does not have
//!     it, or only to read. Back to the token step.
//!   - `not_ready`: the mailbox does not work yet, and more time can help.
//!
//! After an `ok: false` of `setUp`, call `plan` for the next try: it goes on from there. Only for
//! `keyring` the plan is still good. After an `ok: false` of `openMailbox` or `newPassword`, the
//! same call can follow.
//!
//! # `saved(json)`
//! As `AccountSetup.saved`: `{ok: true, id, name, tone}`, or `{ok: false, kind: "failed"}`. After
//! `ok: false` the mailbox works and its password is still here: `saveAgain()` tries again. The
//! account has the calendar of its mailbox, when the version of the mailbox has one.
//!
//! # `updatePlanned(json)`
//! The address must be an account here that is a mailbox on Cloudflare. The token stays after each
//! answer, and the same call can follow.
//! - `{ok: true, state: "update", address, account, now, then}`: the numbers of the version that runs
//!   and of the one that comes. `now` is null when the mailbox does not work, for
//!   example after an update that was interrupted. `account` is the name of the Cloudflare account.
//! - `{ok: true, state: "up_to_date", address, version}`: nothing to do.
//! - `{ok: true, state, address, page}`: Hyperbox does not update it. `page` is a page of Cloudflare
//!   or null. `state` is:
//!   - `no_mailbox`: the Cloudflare account that has the domain has no mailbox for the address.
//!   - `other_mailbox`: it has another one than this account uses, with another URL.
//!   - `not_ours`: its Worker has no mark of Hyperbox.
//!   - `unfinished`: a set-up of this mailbox is not complete.
//!   - `removing`: the mailbox is being deleted.
//!   - `not_answering`: it does not answer, or not to the saved password, so Hyperbox could not see
//!     that the new version works.
//!   - `two_versions`: two versions of the Worker share the requests.
//! - A PROBLEM, or `permission` with `permissions`, `no_domain` (the token does not open the domain),
//!   `keyring`.
//!
//! # `updated(json)`
//! - `{ok: true, state: "done", version}`: the new version works. When it is the first one with a
//!   calendar, the account has that calendar now, or keeps the one that it had.
//! - `{ok: true, state: "went_back", version}`: it did not work in time. The one before runs again;
//!   `version` is its number or null. The token stays for another try.
//! - A PROBLEM, `changed`, `permission`, `not_ready` (the version before does not answer yet) or
//!   `keyring` (nothing changed, and the plan is still good), with `step`: where it stopped.
//!
//! The steps are `check`, `upload` and `answer`, then `back` only when the new version did not work.
//!
//! # `removalPlanned(json)`
//! It needs no account here: a removal can go on from another computer.
//! - `{ok: true, state: "removal", address, domain, account, resumes, goes, records, dmarc_choice,
//!   stays, later_mail, blockers, here, unsent}`:
//!   - `goes`: `[{part, …}]`. `part` is `rule`, `worker` (with `name`), `bucket` (with `name` and
//!     `mail: {messages, bytes, whole}`; with `whole: false` there are more), `calendar` (with
//!     `events`, their number; only when the mailbox says it, and else its calendar goes too),
//!     `discovery` (with `then`: the other mailbox to which the record leads from then on, or null),
//!     `sending`, `routing` or `dmarc`.
//!   - `records`: each DNS record that goes, as in `planned`.
//!   - `dmarc_choice`: null, or a DMARC record that looks like one of a set-up. It goes only with
//!     `remove(true)`.
//!   - `stays`: `[{part, why, …}]` for `sending`, `routing`, `dmarc` and `discovery`. `why` is
//!     `other_mailboxes` or `other_rules` (they need it), both with `addresses: [text]`;
//!     `other_senders`, with `workers: [text]` (these Workers can send mail of the domain);
//!     `not_added` (Hyperbox did not add it), `changed` (its records are not as Hyperbox added
//!     them) or `leads_elsewhere` (the record is for something else).
//!   - `later_mail`: what happens to mail that comes after: `bounces`, `other_rule` (another rule
//!     delivers it), `dropped` (another rule drops it, and the sender hears nothing) or
//!     `other_provider`.
//!   - `blockers`: `[{blocker, page, …}]`; with one or more, `remove()` cannot run. `blocker` is
//!     `worker_in_use` with `by: [text]` (other Workers, queues, domains or rules, also of another
//!     domain of the account, lead to it),
//!     `bucket_in_use` with `by: [text]` (other Workers have it), or `other_files` with `bucket`
//!     (files that are not mail).
//!   - `here`: the mailbox is an account on this computer, which goes too, with its mail here.
//!   - `unsent`: the messages in the Outbox here, which go with the account.
//! - `{ok: true, state, address, page}` with `no_mailbox` (never there, or a removal ended),
//!   `other_mailbox` or `not_ours`, as in `updatePlanned`.
//! - A PROBLEM, `permission` with `permissions`, or `no_domain`.
//!
//! # `mailLeft(count)`
//! How many messages are left, now and then in the step `mail`.
//!
//! # `removed(json)`
//! - `{ok: true, account}`: nothing is left of the mailbox. `account`: it was an account here, which
//!   is gone too.
//! - A PROBLEM, `changed`, `permission` or `not_ready`, with `step`; or `account`: the mailbox is
//!   gone, and the account here is not. A new try starts with `planRemoval`.
//!
//! The steps are `check`, `mark`, `rule`, `deliveries`, `discovery`, `domain`, `mail`, `bucket` and
//! `worker`. `deliveries` waits half a minute for mail on its way. `mail` is not told for a mailbox
//! without a bucket or without code.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        type CloudflareSetup = super::CloudflareSetupRust;

        /// Where the person makes the token (module doc).
        #[qinvokable]
        #[cxx_name = "tokenPage"]
        fn token_page(self: &CloudflareSetup) -> QString;

        /// Starts the flow with this token. Answers with `signedIn`.
        #[qinvokable]
        #[cxx_name = "signIn"]
        fn sign_in(self: Pin<&mut CloudflareSetup>, token: &QString);

        /// Looks what a mailbox for `address` needs, and changes nothing. Answers with `planned`.
        #[qinvokable]
        fn plan(self: Pin<&mut CloudflareSetup>, address: &QString);

        /// Makes what the last `planned` showed: call it only after the person agreed. Answers
        /// with `stepStarted`, then `opened`.
        #[qinvokable]
        #[cxx_name = "setUp"]
        fn set_up(self: Pin<&mut CloudflareSetup>);

        /// Signs in to the `complete` mailbox of the last `planned`. Answers with `opened`.
        #[qinvokable]
        #[cxx_name = "openMailbox"]
        fn open_mailbox(self: Pin<&mut CloudflareSetup>, password: &QString);

        /// Gives the `complete` mailbox a new password: each other computer must sign in again, so
        /// call it only after a clear yes. Answers with `opened`, after up to some minutes.
        #[qinvokable]
        #[cxx_name = "newPassword"]
        fn new_password(self: Pin<&mut CloudflareSetup>);

        /// Saves the account again after a `saved` with `ok: false`.
        #[qinvokable]
        #[cxx_name = "saveAgain"]
        fn save_again(self: Pin<&mut CloudflareSetup>);

        /// Looks what an update of the mailbox of `address` changes. Answers with `updatePlanned`.
        #[qinvokable]
        #[cxx_name = "planUpdate"]
        fn plan_update(self: Pin<&mut CloudflareSetup>, address: &QString);

        /// Does what the last `updatePlanned` showed. Answers with `stepStarted`, then `updated`.
        #[qinvokable]
        fn update(self: Pin<&mut CloudflareSetup>);

        /// Looks what goes with the mailbox of `address`. Answers with `removalPlanned`.
        #[qinvokable]
        #[cxx_name = "planRemoval"]
        fn plan_removal(self: Pin<&mut CloudflareSetup>, address: &QString);

        /// Deletes what the last `removalPlanned` showed, for good, and removes the account from
        /// this computer: call it only after a clear yes. Answers with `stepStarted`, `mailLeft` and
        /// then `removed`.
        #[qinvokable]
        fn remove(self: Pin<&mut CloudflareSetup>, dmarc_too: bool);

        /// Ends the call that runs, without an answer. The token stays. False when it goes on,
        /// because a stop would lose something (module doc).
        #[qinvokable]
        fn stop(self: Pin<&mut CloudflareSetup>) -> bool;

        /// Ends the flow, and nothing of it stays here.
        #[qinvokable]
        fn leave(self: Pin<&mut CloudflareSetup>);

        #[qsignal]
        #[cxx_name = "signedIn"]
        fn signed_in(self: Pin<&mut CloudflareSetup>, json: QString);
        #[qsignal]
        fn planned(self: Pin<&mut CloudflareSetup>, json: QString);
        #[qsignal]
        #[cxx_name = "stepStarted"]
        fn step_started(self: Pin<&mut CloudflareSetup>, step: QString);
        #[qsignal]
        fn opened(self: Pin<&mut CloudflareSetup>, json: QString);
        #[qsignal]
        fn saved(self: Pin<&mut CloudflareSetup>, json: QString);
        #[qsignal]
        #[cxx_name = "updatePlanned"]
        fn update_planned(self: Pin<&mut CloudflareSetup>, json: QString);
        #[qsignal]
        fn updated(self: Pin<&mut CloudflareSetup>, json: QString);
        #[qsignal]
        #[cxx_name = "removalPlanned"]
        fn removal_planned(self: Pin<&mut CloudflareSetup>, json: QString);
        #[qsignal]
        #[cxx_name = "mailLeft"]
        fn mail_left(self: Pin<&mut CloudflareSetup>, count: f64);
        #[qsignal]
        fn removed(self: Pin<&mut CloudflareSetup>, json: QString);
    }

    impl cxx_qt::Threading for CloudflareSetup {}
}

#[cfg(test)]
mod tests;
mod upkeep;

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_cloudflare::{
    Blocker, Cloudflare, Complete, Domain, Mailbox, Permission, Planned, Progress, Reason,
    RemovalStep, Step, Token, UpdateStep, installed_version,
};
use hyperbox_core::contract::model::{Account, MailBackend, ProfileId};
use hyperbox_core::contract::{Error, Result};
use hyperbox_imap::setup::ProblemKind;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::task::AbortHandle;

use crate::account_setup::{check_jmap, secret};
use crate::mailbox_updates;
use crate::service::{Service, service};
use upkeep::{Change, Found};

#[derive(Default)]
pub struct CloudflareSetupRust {
    /// Counts the calls: an answer for an older call is dropped.
    run: u64,
    call: Option<Call>,
    /// Holds the token.
    client: Option<Arc<Cloudflare>>,
    planned: Option<Planned>,
    /// The update or the removal that the last plan showed.
    change: Option<Change>,
    /// The mailbox that works, after its save failed.
    unsaved: Option<Mailbox>,
}

/// A call that was started.
struct Call {
    task: AbortHandle,
    /// Neither `stop` nor `leave` ends the task: only it has the password of a mailbox that works,
    /// or it must see that a new version works.
    sealed: Arc<AtomicBool>,
    /// `leave` lets the task go on: it changes the password early and hears late that it did, or it
    /// deletes a mailbox.
    outlives: Arc<AtomicBool>,
}

/// What a call that opens a mailbox tells the page.
enum Told {
    /// The work starts this step.
    Step(String),
    /// The `opened` answer. After `ok: true` the token has no more work, and `Saved` is next.
    Opened(Value),
    /// The `saved` answer. After `ok: false` the password is only in this mailbox.
    Saved(Value, Mailbox),
    /// The `updated` answer.
    Updated(Value),
    /// The messages that a removal still deletes.
    Left(u64),
    /// The `removed` answer.
    Removed(Value),
}

type Tell = Arc<dyn Fn(Told) + Send + Sync>;

impl Call {
    fn new(task: AbortHandle) -> Self {
        Self {
            task,
            sealed: Arc::default(),
            outlives: Arc::default(),
        }
    }

    /// Runs `work`, which opens a mailbox and gets a listener for the steps, then saves the
    /// account.
    fn open<W>(
        service: &'static Service,
        renews: bool,
        tell: Tell,
        work: impl FnOnce(Box<Progress<'static>>) -> W,
    ) -> Self
    where
        W: Future<Output = Opened> + Send + 'static,
    {
        let sealed = Arc::<AtomicBool>::default();
        let work = work({
            let (sealed, tell) = (sealed.clone(), tell.clone());
            Box::new(move |step| {
                if step == Step::Finish {
                    sealed.store(true, Ordering::Release);
                }
                tell(Told::Step(step_name(&step)));
            })
        });
        let task = service.spawn({
            let sealed = sealed.clone();
            async move {
                match work.await {
                    Ok(mailbox) => {
                        sealed.store(true, Ordering::Release);
                        tell(Told::Opened(json!({ "ok": true })));
                        // A task of its own, with no wait before it: a `stop` that came just now
                        // does not end the save half-way.
                        Self::save(service, mailbox, tell);
                    }
                    Err(json) => tell(Told::Opened(json)),
                }
            }
        });
        Self {
            task,
            sealed,
            outlives: Arc::new(renews.into()),
        }
    }

    fn update(service: &'static Service, tell: Tell, (client, change): Changes) -> Self {
        let sealed = Arc::<AtomicBool>::default();
        let task = service.spawn({
            let sealed = sealed.clone();
            async move {
                let hear = |step: UpdateStep| {
                    if upkeep::must_end(step) {
                        sealed.store(true, Ordering::Release);
                    }
                    tell(Told::Step(step_name(&step)));
                };
                let json = upkeep::update(service, client.as_deref(), change, &hear).await;
                tell(Told::Updated(json));
            }
        });
        Self {
            sealed,
            ..Self::new(task)
        }
    }

    fn remove(
        service: &'static Service,
        tell: Tell,
        (client, change): Changes,
        dmarc_too: bool,
    ) -> Self {
        let outlives = Arc::<AtomicBool>::default();
        let task = service.spawn({
            let outlives = outlives.clone();
            async move {
                let hear = |step: RemovalStep, left: Option<u64>| {
                    if upkeep::began(step) {
                        outlives.store(true, Ordering::Release);
                    }
                    tell(left.map_or_else(|| Told::Step(step_name(&step)), Told::Left));
                };
                let client = client.as_deref();
                let json = upkeep::remove(service, client, change, dmarc_too, &hear).await;
                tell(Told::Removed(json));
            }
        });
        Self {
            outlives,
            ..Self::new(task)
        }
    }

    fn save(service: &'static Service, mailbox: Mailbox, tell: Tell) -> Self {
        let task = service.spawn(async move {
            let json = save(service, &mailbox).await;
            tell(Told::Saved(json, mailbox));
        });
        Self {
            sealed: Arc::new(true.into()),
            ..Self::new(task)
        }
    }

    /// False when the call goes on, because its end would lose something.
    fn stop(&self) -> bool {
        let stops = !self.sealed.load(Ordering::Acquire);
        if stops {
            self.task.abort();
        }
        stops
    }
}

impl CloudflareSetupRust {
    /// A new call starts: the one before it ends, and its answer is dropped.
    fn next_run(&mut self) -> u64 {
        if let Some(call) = self.call.take() {
            call.stop();
        }
        self.run += 1;
        self.run
    }

    /// Nothing of the flow stays here. What must not be cut goes on.
    fn leave(&mut self, service: &'static Service) {
        let run = self.run + 1;
        let left = std::mem::replace(
            self,
            Self {
                run,
                ..Self::default()
            },
        );
        if let Some(call) = left.call
            && !call.outlives.load(Ordering::Acquire)
        {
            call.stop();
        }
        if let Some(mailbox) = left.unsaved {
            Call::save(service, mailbox, Arc::new(|_| {}));
        }
    }
}

impl qobject::CloudflareSetup {
    fn token_page(&self) -> QString {
        QString::from(hyperbox_cloudflare::token_page().as_str())
    }

    fn sign_in(mut self: Pin<&mut Self>, token: &QString) {
        self.as_mut().leave();
        let token = token.to_string();
        let connect = move || Cloudflare::new(Token::new(&token)?);
        let work = async move { sign_in(service(), connect).await };
        self.start(work, |mut setup, answer| {
            let json = match answer {
                Ok((client, json)) => {
                    setup.as_mut().rust_mut().client = Some(Arc::new(client));
                    json
                }
                Err(json) => json,
            };
            setup.signed_in(text(&json));
        });
    }

    fn plan(mut self: Pin<&mut Self>, address: &QString) {
        self.as_mut().rust_mut().planned = None;
        let client = self.client.clone();
        let address = address.to_string();
        let work = async move { plan(service(), client.as_deref(), &address).await };
        self.start(work, |mut setup, answer| {
            let json = match answer {
                Ok(planned) => {
                    let json = planned_json(&planned);
                    setup.as_mut().rust_mut().planned = Some(planned);
                    json
                }
                Err(json) => json,
            };
            setup.planned(text(&json));
        });
    }

    fn set_up(self: Pin<&mut Self>) {
        let held = (self.client.clone(), self.planned.clone());
        self.open(false, |progress| async move {
            set_up(ready(service()).await, held, &*progress).await
        });
    }

    fn open_mailbox(self: Pin<&mut Self>, password: &QString) {
        let planned = self.planned.clone();
        let password = secret(password);
        self.open(false, |_| async move {
            open_mailbox(ready(service()).await, planned, password).await
        });
    }

    fn new_password(self: Pin<&mut Self>) {
        let held = (self.client.clone(), self.planned.clone());
        self.open(true, |_| async move {
            new_password(ready(service()).await, held).await
        });
    }

    fn save_again(mut self: Pin<&mut Self>) {
        let Some(mailbox) = self.as_mut().rust_mut().unsaved.take() else {
            return;
        };
        let tell = self.as_mut().listener();
        self.rust_mut().call = Some(Call::save(service(), mailbox, tell));
    }

    fn plan_update(self: Pin<&mut Self>, address: &QString) {
        let address = address.to_string();
        let work = async move |client: Option<Arc<Cloudflare>>| {
            upkeep::plan_update(service(), client.as_deref(), &address).await
        };
        self.plan_change(work, Self::update_planned);
    }

    fn update(mut self: Pin<&mut Self>) {
        let held = (self.client.clone(), self.change.clone());
        let tell = self.as_mut().listener();
        self.rust_mut().call = Some(Call::update(service(), tell, held));
    }

    fn plan_removal(self: Pin<&mut Self>, address: &QString) {
        let address = address.to_string();
        let work = async move |client: Option<Arc<Cloudflare>>| {
            upkeep::plan_removal(service(), client.as_deref(), address.trim()).await
        };
        self.plan_change(work, Self::removal_planned);
    }

    fn remove(mut self: Pin<&mut Self>, dmarc_too: bool) {
        let held = (self.client.clone(), self.change.clone());
        let tell = self.as_mut().listener();
        self.rust_mut().call = Some(Call::remove(service(), tell, held, dmarc_too));
    }

    /// Runs `look` as a new call, and keeps the change that it found.
    fn plan_change<F>(
        mut self: Pin<&mut Self>,
        look: impl FnOnce(Option<Arc<Cloudflare>>) -> F,
        answer: fn(Pin<&mut Self>, QString),
    ) where
        F: Future<Output = Found> + Send + 'static,
    {
        self.as_mut().rust_mut().change = None;
        let work = look(self.client.clone());
        self.start(work, move |mut setup, (json, change)| {
            setup.as_mut().rust_mut().change = change;
            answer(setup, text(&json));
        });
    }

    fn stop(mut self: Pin<&mut Self>) -> bool {
        let stops = self.call.as_ref().is_none_or(Call::stop);
        if stops {
            self.as_mut().rust_mut().next_run();
        }
        stops
    }

    fn leave(self: Pin<&mut Self>) {
        self.rust_mut().leave(service());
    }

    /// Runs `work` as a new call, then `done` with its result on the GUI thread.
    fn start<T: Send + 'static>(
        mut self: Pin<&mut Self>,
        work: impl Future<Output = T> + Send + 'static,
        done: impl FnOnce(Pin<&mut Self>, T) + Send + 'static,
    ) {
        let run = self.as_mut().rust_mut().next_run();
        let qt = self.qt_thread();
        let task = service().spawn(async move {
            let result = work.await;
            let _ = qt.queue(move |setup| {
                if setup.run == run {
                    done(setup, result);
                }
            });
        });
        self.rust_mut().call = Some(Call::new(task));
    }

    /// Runs `work`, which opens a mailbox, as a new call.
    fn open<W>(
        mut self: Pin<&mut Self>,
        renews: bool,
        work: impl FnOnce(Box<Progress<'static>>) -> W,
    ) where
        W: Future<Output = Opened> + Send + 'static,
    {
        let tell = self.as_mut().listener();
        self.rust_mut().call = Some(Call::open(service(), renews, tell, work));
    }

    /// Brings what a new call tells to the GUI thread, until another call starts.
    fn listener(mut self: Pin<&mut Self>) -> Tell {
        let run = self.as_mut().rust_mut().next_run();
        let qt = self.qt_thread();
        Arc::new(move |told| {
            let _ = qt.queue(move |setup| {
                if setup.run == run {
                    setup.hear(told);
                }
            });
        })
    }

    /// An update or a removal came to its end. `whole`: the token has no more work.
    fn ended(self: Pin<&mut Self>, whole: bool) {
        let mut this = self.rust_mut();
        this.call = None;
        if whole {
            this.client = None;
            this.change = None;
        }
    }

    fn hear(mut self: Pin<&mut Self>, told: Told) {
        match told {
            Told::Step(step) => self.step_started(QString::from(step.as_str())),
            Told::Opened(json) => {
                if json["ok"] == true {
                    let mut this = self.as_mut().rust_mut();
                    this.client = None;
                    this.planned = None;
                }
                self.opened(text(&json));
            }
            Told::Saved(json, mailbox) => {
                let mut this = self.as_mut().rust_mut();
                this.call = None;
                if json["ok"] != true {
                    this.unsaved = Some(mailbox);
                }
                self.saved(text(&json));
            }
            Told::Updated(json) => {
                self.as_mut().ended(json["state"] == "done");
                self.updated(text(&json));
            }
            Told::Left(count) => self.mail_left(count as f64),
            Told::Removed(json) => {
                self.as_mut().ended(json["ok"] == true);
                self.removed(text(&json));
            }
        }
    }
}

/// A mailbox that works, or the `opened` answer that says why there is none.
type Opened = std::result::Result<Mailbox, Value>;

/// The answer of [`ready`].
type Ready = std::result::Result<(), Value>;

/// What the calls before this one left.
type Held = (Option<Arc<Cloudflare>>, Option<Planned>);
type Changes = (Option<Arc<Cloudflare>>, Option<Change>);

fn text(json: &Value) -> QString {
    QString::from(json.to_string().as_str())
}

/// Nothing starts in the demo, and no password is made that the keyring cannot take.
async fn ready(service: &Service) -> Ready {
    if service.is_demo() {
        return Err(failed());
    }
    let keyring = service.keyring_ready().await;
    keyring.map_err(|_| json!({ "ok": false, "kind": "keyring" }))
}

/// The `signedIn` answer, with the client when the token can be used.
async fn sign_in(
    service: &Service,
    connect: impl FnOnce() -> Result<Cloudflare>,
) -> std::result::Result<(Cloudflare, Value), Value> {
    if service.is_demo() {
        return Err(failed());
    }
    let client = connect().map_err(|e| match e {
        Error::Invalid(_) => json!({ "ok": false, "kind": "not_token" }),
        e => problem(&e),
    })?;
    let signed_in = client.sign_in().await.map_err(|e| problem(&e))?;
    if !signed_in.missing.is_empty() {
        return Err(lacks(&signed_in.missing));
    }
    if signed_in.domains.is_empty() {
        return Err(json!({ "ok": false, "kind": "no_domains" }));
    }
    let domains = sorted(signed_in.domains);
    Ok((client, json!({ "ok": true, "domains": domains })))
}

/// The active domains first, then by name. Two accounts can have a domain, and one of them has it
/// active: the plan takes that one, so the list has it only.
fn sorted(mut domains: Vec<Domain>) -> Vec<Domain> {
    domains.sort_by(|a, b| (&a.name, !a.active).cmp(&(&b.name, !b.active)));
    domains.dedup_by(|later, first| later.name == first.name);
    domains.sort_by_key(|d| !d.active);
    domains
}

/// What Cloudflare has for `address`, or the `planned` answer that says why nobody knows.
async fn plan(
    service: &Service,
    client: Option<&Cloudflare>,
    address: &str,
) -> std::result::Result<Planned, Value> {
    if let Some(account) = service.account_with_address(address) {
        return Err(json!({ "ok": false, "kind": "duplicate", "address": account.address }));
    }
    let client = client.ok_or_else(failed)?;
    client.plan(address).await.map_err(|e| match e {
        Error::Invalid(_) => json!({ "ok": false, "kind": "address" }),
        Error::NotFound(_) => json!({ "ok": false, "kind": "no_domain" }),
        e => problem(&e),
    })
}

async fn set_up(ready: Ready, held: Held, progress: &Progress<'_>) -> Opened {
    ready?;
    let (Some(client), Some(Planned::SetUp(plan))) = held else {
        return Err(changed());
    };
    client.set_up(&plan, progress).await.map_err(|stopped| {
        let (step, reason) = (step_name(&stopped.step), &stopped.reason);
        log::warn!("the mailbox set-up stopped in the step {step}: {reason:?}");
        let mut json = reason_json(reason);
        json["step"] = json!(step);
        json
    })
}

/// Signs in with the password that another computer has, before anything is saved.
async fn open_mailbox(ready: Ready, planned: Option<Planned>, password: String) -> Opened {
    ready?;
    let Some(Planned::Complete(Complete {
        address, session, ..
    })) = planned
    else {
        return Err(changed());
    };
    match check_jmap(&session, &address, &password).await {
        Ok(_) => {
            // Without an answer the account has no calendar yet: the next look gives it.
            let said = installed_version(&session, &address, &password).await;
            Ok(Mailbox {
                version: said.filter(|said| said.works).map(|said| said.version),
                address,
                session,
                password,
            })
        }
        Err(kind) => {
            let kind = match kind {
                ProblemKind::WrongPassword => "password",
                ProblemKind::Offline => "offline",
                _ => "not_ready",
            };
            Err(json!({ "ok": false, "kind": kind }))
        }
    }
}

async fn new_password(ready: Ready, held: Held) -> Opened {
    ready?;
    let (Some(client), Some(Planned::Complete(complete))) = held else {
        return Err(changed());
    };
    client.new_password(&complete).await.map_err(|reason| {
        log::warn!("the mailbox got no new password: {reason:?}");
        reason_json(&reason)
    })
}

/// Adds the mailbox as a JMAP account with the name that each other domain gets, and with its
/// calendar. The `saved` answer.
async fn save(service: &Service, mailbox: &Mailbox) -> Value {
    let address = mailbox.address.as_str();
    // Another page added this mailbox since the plan. The newer password is the one that opens it.
    let there = service.account_with_address(address).filter(
        |a| matches!(&a.mail.backend, MailBackend::Jmap { session } if *session == mailbox.session),
    );
    if let Some(account) = there {
        let saves = async {
            // A mailbox that was deleted, and made again since.
            if mailbox_updates::is_ending(&account) {
                service.set_mailbox_ending(account.id, false).await?;
            }
            service
                .change_password(account.id, &mailbox.password)
                .await?;
            match mailbox.version {
                Some(version) => service.connect_mailbox_calendar(account.id, version).await,
                None => Ok(()),
            }
        };
        return match saves.await {
            Ok(()) => saved(&account),
            Err(e) => {
                log::error!("the new password of the mailbox was not saved: {e}");
                failed()
            }
        };
    }
    let name = address
        .rsplit_once('@')
        .map_or(address, |(_, domain)| domain);
    let added = service
        .add_jmap_account(
            address,
            name,
            ProfileId::Generic,
            mailbox.session.clone(),
            mailbox.password.clone(),
            mailbox
                .version
                .and_then(|version| mailbox_updates::calendar(&mailbox.session, version)),
        )
        .await;
    match added {
        Ok(account) => saved(&account),
        Err(e) => {
            log::error!("the account of the mailbox was not saved: {e}");
            failed()
        }
    }
}

fn saved(account: &Account) -> Value {
    json!({ "ok": true, "id": account.id.0, "name": account.name, "tone": account.tone })
}

fn failed() -> Value {
    json!({ "ok": false, "kind": "failed" })
}

fn changed() -> Value {
    json!({ "ok": false, "kind": "changed" })
}

/// The PROBLEM of the module doc.
fn problem(error: &Error) -> Value {
    let kind = match error {
        Error::Offline(_) => "offline",
        Error::Auth(_) => "refused",
        Error::Server { retry_after, .. } => {
            return json!({ "ok": false, "kind": "busy", "retry_after": retry_after });
        }
        Error::Rejected(_)
        | Error::SendUnconfirmed
        | Error::CursorExpired(_)
        | Error::NotFound(_)
        | Error::Invalid(_)
        | Error::Parse(_)
        | Error::Storage(_)
        | Error::Blocked { .. } => {
            log::warn!("Cloudflare did not do what Hyperbox asked: {error}");
            "failed"
        }
    };
    json!({ "ok": false, "kind": kind })
}

fn reason_json(reason: &Reason) -> Value {
    match reason {
        Reason::Changed => changed(),
        Reason::Permission(permission) => lacks(&[*permission]),
        Reason::NotReady { .. } => json!({ "ok": false, "kind": "not_ready" }),
        Reason::Failed(error) => problem(error),
    }
}

fn lacks(permissions: &[Permission]) -> Value {
    let permissions: Vec<Value> = permissions.iter().map(|p| permission_json(*p)).collect();
    json!({ "ok": false, "kind": "permission", "permissions": permissions })
}

/// The PERMISSION of the module doc.
fn permission_json(permission: Permission) -> Value {
    let mut json = json!(permission.row());
    json["permission"] = json!(permission);
    json
}

fn step_name(step: &impl Serialize) -> String {
    json!(step).as_str().unwrap_or_default().to_owned()
}

fn planned_json(planned: &Planned) -> Value {
    match planned {
        Planned::Complete(complete) => {
            json!({ "ok": true, "state": "complete", "address": complete.address })
        }
        Planned::SetUp(plan) => {
            let mut json = json!(plan);
            json["ok"] = json!(true);
            json["state"] = json!("set_up");
            json["blockers"] = plan.blockers.iter().map(blocker_json).collect();
            json
        }
    }
}

fn blocker_json(blocker: &Blocker) -> Value {
    let mut json = json!(blocker);
    json["page"] = json!(blocker.page());
    if let Blocker::Permission { permission } = blocker {
        json["permission"] = permission_json(*permission);
    }
    json
}
