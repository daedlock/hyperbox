//! The update of a mailbox in use: the new code, with everything else as it is.
//!
//! - **Nothing of the mail changes.** The Durable Object and the bucket stay; the new code changes
//!   the store itself when it starts (`services/mailbox/src/store.ts`). A delivery in the moment of
//!   the change works or fails, and after a failure the sender tries again.
//! - **Cloudflare copies the bindings** from the version that is there: the password too, which
//!   Hyperbox neither reads nor writes, and what the person added.
//! - **The marks do not change**: to another set-up the mailbox is complete at each moment.
//! - **The way back.** When the new version does not work in time, the one before it runs again. Its
//!   id is in the tag of the new version, so an update that was interrupted finds it: a new plan and
//!   a new update go on from there.
//! - **Two updates at the same time** upload the same code twice. One goes back only while its own
//!   version is in use.
//! - **The proof is of the store too.** The Worker and its Durable Object can run different versions
//!   for some time, so `/version` says both. The new version works when both have its number and the
//!   folders come. Each change of the version is for the Durable Object at once
//!   ([`account::use_version`]).

use hyperbox_jmap::Jmap;
use serde::Serialize;

use crate::Cloudflare;
use crate::account::{self, LATEST, Zone};
use crate::address::Address;
use crate::error::OLD_PASSWORD;
use crate::marks::{Marks, State};
use crate::permission::Permission;
use crate::plan;
use crate::setup::{ANSWERS_WITHIN, Done, Mailbox, Reason, Stopped, needs};
use crate::web::{Look, Said};
use crate::worker;

/// The address is there, so new code needs less than a minute.
const UPDATED_WITHIN: u32 = 180;
/// Cloudflare changes the code in one place after the other, and for about half a minute the older
/// code still gives some answers. So the right version must come again and again: this many times,
/// with so many seconds before each.
const STEADY: (u32, u32) = (6, 5);

/// What Hyperbox found for the update of a mailbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlannedUpdate {
    Update(Box<UpdatePlan>),
    /// It has the version of this Hyperbox, or a newer one. Hyperbox never puts an older one in.
    UpToDate {
        version: u32,
    },
    /// The Cloudflare account of this token has no mailbox for the address.
    NoMailbox,
    /// The Cloudflare account has a mailbox for the address with another URL than the one of the
    /// sign-in. It gets no password.
    OtherMailbox,
    /// The account has a Worker with the name of the mailbox and without the mark of Hyperbox.
    NotOurs,
    /// The set-up is not complete: it goes on with a new plan of a set-up.
    Unfinished,
    /// The person deletes this mailbox, and the removal is not at its end.
    Removing,
    /// The mailbox does not answer, or not to this password. Hyperbox could not see that the new
    /// version works, so it changes nothing.
    NotAnswering,
    /// The person lets two versions of the Worker share the requests (a gradual deployment).
    TwoVersions,
}

impl PlannedUpdate {
    /// Cloudflare's page where the person changes what is in the way.
    pub fn page(&self) -> Option<String> {
        matches!(self, Self::NotOurs | Self::TwoVersions).then(|| plan::dash(plan::WORKERS))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdatePlan {
    pub address: String,
    /// The Cloudflare account that has the mailbox.
    pub account: String,
    /// The URL of the JMAP session. It stays the same.
    pub session: String,
    /// The version that works now; `None` when the mailbox does not, for example after an update that
    /// was interrupted.
    pub now: Option<u32>,
    pub then: u32,
    #[serde(skip)]
    own: Own,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Own {
    zone: Zone,
    name: String,
    host: String,
    /// The version that is in use, and the one to go back to.
    used: String,
    before: String,
}

/// What the mailbox answers at its address.
struct Opened {
    version: Option<u32>,
    /// The Worker answers with a failure. Without this and without a version nobody knows how it is.
    fails: bool,
    /// The mail can be read. The version alone does not need the store.
    works: bool,
}

impl Opened {
    async fn look(cloudflare: &Cloudflare, jmap: &Jmap, host: &str, mailbox: &Mailbox) -> Self {
        let sign_in = (mailbox.address.as_str(), mailbox.password.as_str());
        let look = cloudflare.web.look(host, sign_in).await;
        let said = match look {
            Look::Said(said) => Some(said),
            Look::Failed | Look::Nothing => None,
        };
        Self {
            version: said.map(|said| said.version),
            fails: look == Look::Failed,
            works: said.is_some_and(Said::is_open) && jmap.folders().await.is_ok(),
        }
    }
}

/// A step of an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStep {
    /// The mailbox is still as the plan says.
    Check,
    /// The new version goes to Cloudflare and is in use.
    Upload,
    /// The new version answers, and opens the mailbox.
    Answer,
    /// Only when it did not: the version before it is in use again, and answers.
    Back,
}

/// The end of an update that did not stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Updated {
    /// The new version works.
    Done { version: u32 },
    /// The new version did not work in time. The one before it runs again, and works.
    WentBack,
}

pub type UpdateProgress<'a> = dyn Fn(UpdateStep) + Send + Sync + 'a;

pub(crate) async fn plan(cloudflare: &Cloudflare, mailbox: &Mailbox) -> Done<PlannedUpdate> {
    let api = &cloudflare.api;
    let address = &Address::parse(&mailbox.address).map_err(Reason::Failed)?;
    let zone = plan::find_zone(api, &address.domain)
        .await
        .map_err(Reason::Failed)?;
    let name = address.name();
    let (worker, workers_dev) = tokio::join!(
        account::worker(api, &zone.account, &name),
        account::workers_dev(api, &zone.account),
    );
    let refused = needs(Permission::Workers);
    let Some(worker) = worker.map_err(&refused)? else {
        return Ok(PlannedUpdate::NoMailbox);
    };
    let marks = Marks::read(&worker.tags, &address.full);
    match marks.map(|m| m.state) {
        None => return Ok(PlannedUpdate::NotOurs),
        Some(State::SettingUp) => return Ok(PlannedUpdate::Unfinished),
        Some(State::Removing) => return Ok(PlannedUpdate::Removing),
        Some(State::Complete) => {}
    }
    let workers_dev = workers_dev
        .map_err(&refused)?
        .ok_or_else(|| Reason::Failed(plan::no_address()))?;
    let host = plan::host(&name, &workers_dev);
    // The domain can be in another account now, with a mailbox that is not the one of this password.
    if plan::session(&host) != mailbox.session {
        return Ok(PlannedUpdate::OtherMailbox);
    }
    let jmap = cloudflare.jmap(&host, mailbox).map_err(Reason::Failed)?;
    let (used, opened) = tokio::join!(
        account::in_use(api, &zone.account, &name),
        Opened::look(cloudflare, &jmap, &host, mailbox),
    );
    let Opened {
        version,
        fails,
        works,
    } = opened;
    let then = worker::built_version();
    let now = version.filter(|_| works);
    if let Some(version) = version.filter(|v| *v > then || (*v == then && works)) {
        return Ok(PlannedUpdate::UpToDate { version });
    }
    let Some(used) = used.map_err(&refused)? else {
        return Ok(PlannedUpdate::TwoVersions);
    };
    // It can work for everybody else, and then an older version must not take its place.
    if version.is_none() && !fails {
        return Ok(PlannedUpdate::NotAnswering);
    }
    let before = if now.is_some() {
        used.clone()
    } else {
        let there = account::version(api, &zone.account, &worker.id, &used)
            .await
            .map_err(&refused)?;
        match worker::updated(&there) {
            Some((version, before)) if version <= then => before.to_owned(),
            // Nothing better ran before, as far as Hyperbox knows, but newer code can repair it.
            None if version.is_some_and(|version| version < then) => used.clone(),
            // An update of a newer Hyperbox stopped here: that one knows what to do.
            _ => return Ok(PlannedUpdate::NotAnswering),
        }
    };
    Ok(PlannedUpdate::Update(Box::new(UpdatePlan {
        address: address.full.clone(),
        account: zone.account_name.clone(),
        session: mailbox.session.clone(),
        now,
        then,
        own: Own {
            zone,
            name,
            host,
            used,
            before,
        },
    })))
}

pub(crate) async fn update(
    cloudflare: &Cloudflare,
    agreed: &UpdatePlan,
    password: &str,
    progress: &UpdateProgress<'_>,
) -> Result<Updated, Stopped<UpdateStep>> {
    let start = |step| {
        progress(step);
        move |reason| Stopped { step, reason }
    };
    let run = Run {
        cloudflare,
        own: &agreed.own,
        then: agreed.then,
        mailbox: Mailbox {
            address: agreed.address.clone(),
            session: agreed.session.clone(),
            password: password.to_owned(),
            version: agreed.now,
        },
    };

    let at = start(UpdateStep::Check);
    run.check(agreed).await.map_err(at)?;
    let at = start(UpdateStep::Upload);
    let uploaded = run.upload().await.map_err(at)?;
    let at = start(UpdateStep::Answer);
    let is_new = |version| version >= agreed.then;
    if run.works(is_new, UPDATED_WITHIN).await.map_err(at)? {
        return Ok(Updated::Done {
            version: agreed.then,
        });
    }
    let at = start(UpdateStep::Back);
    run.go_back(&uploaded).await.map_err(at)?;
    Ok(Updated::WentBack)
}

struct Run<'a> {
    cloudflare: &'a Cloudflare,
    own: &'a Own,
    then: u32,
    mailbox: Mailbox,
}

impl Run<'_> {
    async fn check(&self, agreed: &UpdatePlan) -> Done<()> {
        let now = plan(self.cloudflare, &self.mailbox).await?;
        if now == PlannedUpdate::Update(Box::new(agreed.clone())) {
            Ok(())
        } else {
            Err(Reason::Changed)
        }
    }

    /// The id of the version that is in use.
    async fn used(&self) -> Done<Option<String>> {
        let api = &self.cloudflare.api;
        account::in_use(api, &self.own.zone.account, &self.own.name)
            .await
            .map_err(needs(Permission::Workers))
    }

    /// The id of the new version.
    async fn upload(&self) -> Done<String> {
        let api = &self.cloudflare.api;
        let Own {
            zone, name, used, ..
        } = self.own;
        let refused = needs(Permission::Workers);
        // The last look: a removal can have started, or another update.
        let worker = account::worker(api, &zone.account, name)
            .await
            .map_err(&refused)?
            .ok_or(Reason::Changed)?;
        let marks = Marks::read(&worker.tags, &self.mailbox.address);
        if marks.is_none_or(|m| m.state != State::Complete)
            || self.used().await?.as_ref() != Some(used)
        {
            return Err(Reason::Changed);
        }
        let (now, latest) = tokio::join!(
            account::version(api, &zone.account, &worker.id, used),
            account::version(api, &zone.account, &worker.id, LATEST),
        );
        let now = now.map_err(&refused)?;
        // A new password is a new version. When one comes between this look and the upload,
        // "latest" has it, and the id of the version in use would bring the old password back. But a
        // version that the person uploaded and does not use is not the one to copy.
        let from = if latest.map_err(&refused)?.id == now.id {
            LATEST
        } else {
            &now.id
        };
        let next = worker::next_version(&now, from, &self.own.before);
        let made = account::upload(api, &zone.account, &worker.id, next)
            .await
            .map_err(refused)?;
        // A new password or another update can have come with the upload.
        self.change(used, &made.id).await?;
        Ok(made.id)
    }

    /// A version that is `wanted` answers in time and goes on to answer, and the mail can be read.
    async fn works(&self, wanted: impl Fn(u32) -> bool, seconds: u32) -> Done<bool> {
        let host = &self.own.host;
        let jmap = self
            .cloudflare
            .jmap(host, &self.mailbox)
            .map_err(Reason::Failed)?;
        let mut wait = self.cloudflare.pace.wait(seconds);
        loop {
            let Opened { version, works, .. } =
                Opened::look(self.cloudflare, &jmap, host, &self.mailbox).await;
            if works && version.is_some_and(&wanted) && self.is_steady(&wanted).await {
                return Ok(true);
            }
            if !wait.again().await {
                return Ok(false);
            }
        }
    }

    async fn is_steady(&self, wanted: impl Fn(u32) -> bool) -> bool {
        let sign_in = (
            self.mailbox.address.as_str(),
            self.mailbox.password.as_str(),
        );
        let (looks, seconds) = STEADY;
        for _ in 0..looks {
            self.cloudflare.pace.sleep(seconds).await;
            let said = self.cloudflare.web.version(&self.own.host, sign_in).await;
            if !said.is_some_and(|said| said.is_open() && wanted(said.version)) {
                return false;
            }
        }
        true
    }

    /// Puts the version `to` in the place of `from`. When another one is in use, for example with a new
    /// password, it is not ours to change.
    async fn change(&self, from: &str, to: &str) -> Done<()> {
        if self.used().await?.as_deref() != Some(from) {
            return Err(Reason::Changed);
        }
        let Own { zone, name, .. } = self.own;
        match account::use_version(&self.cloudflare.api, &zone.account, name, to).await {
            Err(refusal) if refusal.is(OLD_PASSWORD) => Err(Reason::Changed),
            done => done.map_err(needs(Permission::Workers)),
        }
    }

    async fn go_back(&self, uploaded: &str) -> Done<()> {
        self.change(uploaded, &self.own.before).await?;
        if self
            .works(|version| version < self.then, ANSWERS_WITHIN)
            .await?
        {
            Ok(())
        } else {
            Err(Reason::NotReady { last: None })
        }
    }
}
