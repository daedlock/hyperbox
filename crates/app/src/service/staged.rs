//! `HYPERBOX_DEMO_STATE`: the demo in one sync state, for the tests and captures of the main
//! window's loading, offline and empty states. The demo Accounts then sync from a
//! [`Staged`] source in place of the plain demo source:
//!
//! | Value | The first sync |
//! | --- | --- |
//! | `loading` | never answers: the list stays in its first load |
//! | `slow` | answers after [`SLOW`]: the first load, then the mail |
//! | `offline` | fails with `Offline` (no network) |
//! | `busy` | fails once with `Server` and a 60 s `retry_after` (Gmail's quota answer); the next try ("Retry", or after the wait) gets the mail |
//! | `paged` | answers after [`SLOW`] with its first [`PAGED`] Messages (of ten copies of the demo mail), then never again: a first sync that has filled the list and goes on |
//! | `empty` | answers with no mail |
//! | `body-retry` | folder headers arrive. The first two foreground body requests fail offline and at the server, then succeed |
//! | `slow-files` | the mail at once; each attachment arrives over [`SLOW_FILE`] with progress |
//! | `folders` | account sync stays pending. Opening a folder returns headers; reopening Sent reveals a second batch |
//! | `older` | account sync stays pending; folders page from the server. The first older page fails at the server once ("Try again" gets it), then the pages go on to the folder's end |
//! | `body-slow`, `body-offline`, `body-failed`, `body-busy`, `body-deleted` | the first sync brings headers only (with their previews); an opened message's body then takes 6 s, or fails: no network (the account goes offline), at the server, a server that asks to wait 60 s, gone from the server |
//! | `older-offline`, `older-busy`, `older-signin` | as `older`, but every older page fails: no network, a server that asks to wait 60 s, a sign-in that expired |
//! | `fix-outlook`, `fix-fastmail`, `fix-consent`, `fix-bridge` | one Account needs the person (see [`Fix`]); the others sync as the demo |
//! | `fix-smtp` | the Work Account is Microsoft 365 on IMAP and SMTP, and sends through Graph: its tenant turned SMTP AUTH off. Every Account syncs |

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use hyperbox_core::contract::model::{
    Account, AccountId, CredentialRef, Flags, GrantId, ProfileId,
};
use hyperbox_core::contract::source::{
    Action, Applied, Change, Changes, MailCapabilities, MailSource, MailSubmission, Priority,
    Progress, RemoteFolder, RemoteSummary, SearchPage, SentCopy, SyncCursor,
};
use hyperbox_core::contract::{Blocked, BoxFuture, Error, Result};
use hyperbox_demo::DemoSource;
use hyperbox_imap::{ImapSettings, Security, Server};

/// How long a `slow` (or `paged`) first sync takes: longer than `delay-skeleton` (300 ms), so the
/// skeleton shows and then hands over to the rows.
pub const SLOW: Duration = Duration::from_millis(1500);

/// How long one attachment takes in `slow-files`, in 40 steps.
pub const SLOW_FILE: Duration = Duration::from_secs(4);

/// The Messages of a `paged` first page: more threads than one list screen holds.
pub const PAGED: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Loading,
    Slow,
    Offline,
    Busy,
    Paged,
    Empty,
    Folders,
    BodyRetry,
    Search,
    SlowFiles,
    Older(OlderEnd),
    Body(BodyEnd),
    Fix(Fix),
}

/// The Account that needs the person in the `fix-` stages: its syncs fail with [`Fix::error`]
/// until the person's second fix (a new app password, Try again). The first fix fails, so a
/// test sees both answers. Outlook's fix is a sign-in in the browser, which the demo has not:
/// it never syncs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    /// Outlook.com refuses IMAP (`Auth`): "Turn on IMAP in Outlook settings".
    Outlook,
    /// Fastmail refuses the app password (`Auth`): "Your plan may not allow mail apps".
    Fastmail,
    /// Microsoft 365 needs an approval (`Blocked::AdminConsent`).
    Consent,
    /// Proton Mail Bridge shows a new certificate (`Blocked::TrustChanged`); "Trust the new
    /// certificate" tries it again, and it syncs.
    Bridge,
    /// Microsoft 365 turned SMTP AUTH off: the mail syncs, and messages go through Graph
    /// (`Service::sends_through_graph`). Nothing to fix; the Sending row says it.
    Smtp,
}

/// The certificates of `fix-bridge`: the one trusted before Bridge was installed again
/// (artboard FixBridgeCert), and the new one.
const BRIDGE_WAS: (&str, &str) = (
    "b42e917c0a5fd3681ec24b9077af13e56d08f13a9c52be0427d96a81f03ce722",
    "2026-03-02",
);
const BRIDGE_NOW: (&str, &str) = (
    "1ac7309ef4620bd855e17a2c943fb608e9417dc312a658fb0e932d74c861bf35",
    "2026-11-18",
);

/// Bridge's new certificate in `fix-bridge`, as `Service::bridge_certificates` gives it.
pub fn bridge_now() -> serde_json::Value {
    serde_json::json!({ "fingerprint": BRIDGE_NOW.0, "validFrom": BRIDGE_NOW.1 })
}

/// The approval page in `fix-consent`, as the token server gives it (no real client id).
pub const CONSENT_PAGE: &str = "https://login.microsoftonline.com/organizations/adminconsent?client_id=00000000-0000-0000-0000-000000000000";

impl Fix {
    /// The demo Account it changes: Fastmail is the second, Outlook and Work the third.
    pub fn tone(self) -> u8 {
        match self {
            Fix::Fastmail => 2,
            Fix::Outlook | Fix::Consent | Fix::Bridge | Fix::Smtp => 3,
        }
    }

    fn refusals(self) -> usize {
        match self {
            Fix::Outlook => usize::MAX,
            Fix::Fastmail | Fix::Consent => 2,
            Fix::Bridge => 1,
            Fix::Smtp => 0,
        }
    }

    fn error(self) -> Error {
        match self {
            Fix::Outlook | Fix::Fastmail => Error::Auth("demo: refused".into()),
            Fix::Consent => Error::Blocked {
                reason: Blocked::AdminConsent,
                help: Some(CONSENT_PAGE.into()),
            },
            Fix::Bridge => Error::Blocked {
                reason: Blocked::TrustChanged,
                help: None,
            },
            // What SMTP says; the mail never fails (no refusals).
            Fix::Smtp => Error::Blocked {
                reason: Blocked::SmtpAuthOff,
                help: None,
            },
        }
    }

    /// The demo Account as the provider's: its profile, sign-in and servers. The demo's mail
    /// rules and settings stay.
    pub fn account(self, demo: Account) -> Account {
        let account = match self {
            Fix::Fastmail => {
                let tls = |host: &str, port| Server {
                    host: host.into(),
                    port,
                    security: Security::Tls,
                };
                let settings = ImapSettings {
                    imap: tls("imap.fastmail.com", 993),
                    smtp: tls("smtp.fastmail.com", 465),
                    user: "me@fastmail.com".into(),
                    sent_copy: true,
                };
                super::password_account(
                    "me@fastmail.com".into(),
                    "Fastmail".into(),
                    demo.tone,
                    ProfileId::Fastmail,
                    &settings,
                    None,
                )
            }
            Fix::Bridge => {
                let starttls = |port| Server {
                    host: "127.0.0.1".into(),
                    port,
                    security: Security::StartTls,
                };
                let settings = ImapSettings {
                    imap: starttls(1143),
                    smtp: starttls(1025),
                    user: "me@proton.me".into(),
                    sent_copy: false,
                };
                let mut account = super::password_account(
                    "me@proton.me".into(),
                    "Proton".into(),
                    demo.tone,
                    ProfileId::Proton,
                    &settings,
                    None,
                );
                let trusted = super::bridge::Trusted {
                    fingerprint: hyperbox_imap::Fingerprint::parse(BRIDGE_WAS.0)
                        .expect("a fingerprint"),
                    valid_from: Some(BRIDGE_WAS.1.into()),
                };
                super::bridge::record_trusted(&mut account, &trusted);
                account
            }
            // An Outlook.com Account from before the move to Graph: still on IMAP and SMTP until its move
            // to Graph, which is where Outlook's IMAP switch can stop it.
            Fix::Outlook => imap_microsoft("you@outlook.com", "Outlook", demo.tone),
            // A Microsoft 365 Account on IMAP and SMTP, whose sends go through Graph.
            Fix::Smtp => imap_microsoft("you@work.example.com", "Work", demo.tone),
            Fix::Consent => super::microsoft::microsoft_account(
                "you@work.example.com".into(),
                "Work".into(),
                demo.tone,
            ),
        };
        Account {
            semantics: demo.semantics,
            settings: demo.settings,
            ..account
        }
    }
}

/// A Microsoft Account on IMAP and SMTP (Outlook.com from before the move to Graph, or Microsoft 365).
fn imap_microsoft(address: &str, name: &str, tone: u8) -> Account {
    let (mail, submit) =
        hyperbox_backends::microsoft_settings(address).services(CredentialRef::OAuth {
            grant: GrantId::Mail,
        });
    Account {
        mail,
        submit,
        ..super::microsoft::microsoft_account(address.into(), name.into(), tone)
    }
}

/// How an opened message's body comes in the `body-` stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyEnd {
    Slow,
    Offline,
    Failed,
    Busy,
    Deleted,
}

/// How the older pages of the `older` stages fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OlderEnd {
    Once,
    Offline,
    Busy,
    SignIn,
}

impl OlderEnd {
    fn error(self) -> Error {
        match self {
            OlderEnd::Once => Error::Server {
                message: "demo: older page failed".into(),
                retry_after: None,
            },
            OlderEnd::Offline => Error::Offline("demo: no network".into()),
            OlderEnd::Busy => Error::Server {
                message: "demo: quota".into(),
                retry_after: Some(60),
            },
            OlderEnd::SignIn => Error::Auth("demo: sign-in expired".into()),
        }
    }
}

impl Stage {
    /// The stage `HYPERBOX_DEMO_STATE` names; `None` for no value or an unknown one.
    pub fn from_env() -> Option<Self> {
        Self::parse(&std::env::var("HYPERBOX_DEMO_STATE").ok()?)
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "loading" => Some(Stage::Loading),
            "slow" => Some(Stage::Slow),
            "offline" => Some(Stage::Offline),
            "busy" => Some(Stage::Busy),
            "paged" => Some(Stage::Paged),
            "empty" => Some(Stage::Empty),
            "body-retry" => Some(Stage::BodyRetry),
            "search" => Some(Stage::Search),
            "folders" => Some(Stage::Folders),
            "slow-files" => Some(Stage::SlowFiles),
            "body-slow" => Some(Stage::Body(BodyEnd::Slow)),
            "body-offline" => Some(Stage::Body(BodyEnd::Offline)),
            "body-failed" => Some(Stage::Body(BodyEnd::Failed)),
            "body-busy" => Some(Stage::Body(BodyEnd::Busy)),
            "body-deleted" => Some(Stage::Body(BodyEnd::Deleted)),
            "older" => Some(Stage::Older(OlderEnd::Once)),
            "older-offline" => Some(Stage::Older(OlderEnd::Offline)),
            "older-busy" => Some(Stage::Older(OlderEnd::Busy)),
            "older-signin" => Some(Stage::Older(OlderEnd::SignIn)),
            "fix-outlook" => Some(Stage::Fix(Fix::Outlook)),
            "fix-fastmail" => Some(Stage::Fix(Fix::Fastmail)),
            "fix-consent" => Some(Stage::Fix(Fix::Consent)),
            "fix-bridge" => Some(Stage::Fix(Fix::Bridge)),
            "fix-smtp" => Some(Stage::Fix(Fix::Smtp)),
            _ => None,
        }
    }
}

/// A demo source whose sync behaves as its [`Stage`] says; everything else is the demo's.
pub struct Staged {
    stage: Stage,
    demo: DemoSource,
    /// `busy`: the server already said to wait once.
    waited: AtomicBool,
    sent_opened: AtomicBool,
    sync_ready: AtomicBool,
    body_attempts: AtomicUsize,
    /// The syncs left that fail in a `fix-` stage (0 for the other Accounts).
    refusals: AtomicUsize,
}

impl Staged {
    pub fn new(stage: Stage, tone: u8) -> Self {
        let demo = match stage {
            Stage::Empty => DemoSource::repeated(tone, 0),
            Stage::Paged => DemoSource::repeated(tone, 10),
            Stage::Folders | Stage::Search => DemoSource::repeated(tone, 2),
            Stage::Older(_) => DemoSource::repeated(tone, 8),
            _ => DemoSource::new(tone),
        };
        Self {
            stage,
            demo,
            waited: AtomicBool::new(false),
            sent_opened: AtomicBool::new(false),
            sync_ready: AtomicBool::new(false),
            body_attempts: AtomicUsize::new(0),
            refusals: AtomicUsize::new(match stage {
                Stage::Fix(fix) if fix.tone() == tone => fix.refusals(),
                _ => 0,
            }),
        }
    }

    /// Spends one refusal: true while any are left.
    fn refuse_once(&self) -> bool {
        let mut left = self.refusals.load(Ordering::SeqCst);
        while left > 0 {
            match self
                .refusals
                .compare_exchange(left, left - 1, Ordering::SeqCst, Ordering::SeqCst)
            {
                Ok(_) => return true,
                Err(now) => left = now,
            }
        }
        false
    }
}

impl MailSource for Staged {
    fn connect(&self) -> BoxFuture<'_, Result<MailCapabilities>> {
        self.demo.connect()
    }

    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>> {
        self.demo.folders()
    }

    fn sync<'a>(
        &'a self,
        since: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(async move {
            if let Stage::Fix(fix) = self.stage
                && self.refuse_once()
            {
                return Err(fix.error());
            }
            match self.stage {
                Stage::Body(BodyEnd::Offline) if since.is_some() => {
                    return Err(Error::Offline("demo: no network".into()));
                }
                Stage::Body(_) if since.is_some() => std::future::pending::<()>().await,
                Stage::Body(_) => {
                    let mut page = self.demo.sync(None, limit).await?;
                    page.changes = page.changes.into_iter().map(headers_only).collect();
                    // The next call goes offline (body-offline) or waits.
                    page.more = true;
                    return Ok(page);
                }
                Stage::Loading | Stage::Folders | Stage::BodyRetry | Stage::Older(_) => {
                    std::future::pending::<()>().await
                }
                Stage::Slow if since.is_none() => tokio::time::sleep(SLOW).await,
                Stage::Offline => return Err(Error::Offline("demo: no network".into())),
                Stage::Busy if !self.waited.swap(true, Ordering::SeqCst) => {
                    return Err(Error::Server {
                        message: "demo: quota".into(),
                        retry_after: Some(60),
                    });
                }
                Stage::Paged if since.is_some() => std::future::pending::<()>().await,
                Stage::Paged => {
                    tokio::time::sleep(SLOW).await;
                    return self.demo.sync(None, limit.min(PAGED)).await;
                }
                Stage::Slow
                | Stage::Busy
                | Stage::Empty
                | Stage::Search
                | Stage::SlowFiles
                | Stage::Fix(_) => {}
            }
            let mut page = self.demo.sync(since, limit).await?;
            if self.stage == Stage::Search {
                page.changes
                    .retain(|c| !matches!(c, Change::New(m) if m.remote_id.ends_with("-c1")));
            }
            self.sync_ready.store(true, Ordering::Release);
            Ok(page)
        })
    }

    fn folder_page<'a>(
        &'a self,
        folder: &'a str,
        from: Option<&'a SyncCursor>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Changes>> {
        Box::pin(async move {
            match self.stage {
                Stage::Loading => std::future::pending::<()>().await,
                Stage::Slow if !self.sync_ready.load(Ordering::Acquire) => {
                    tokio::time::sleep(SLOW).await
                }
                Stage::Offline => return Err(Error::Offline("demo: no network".into())),
                Stage::Busy if !self.sync_ready.load(Ordering::Acquire) => {
                    return Err(Error::Server {
                        message: "demo: quota".into(),
                        retry_after: Some(60),
                    });
                }
                Stage::Older(end)
                    if from.is_some()
                        && (end != OlderEnd::Once || !self.waited.swap(true, Ordering::SeqCst)) =>
                {
                    tokio::time::sleep(SLOW).await;
                    return Err(end.error());
                }
                Stage::Older(_) if from.is_some() => {
                    // Long enough for the skeleton rows (delay-skeleton) to show.
                    tokio::time::sleep(SLOW).await
                }
                Stage::Paged => {
                    // This fixture's server exposes only its first account page.
                    tokio::time::sleep(SLOW).await;
                    let mut page = self.demo.sync(None, PAGED).await?;
                    page.changes.retain(|change| matches!(change, Change::New(m) if m.folders.iter().any(|f| f == folder)));
                    page.more = false;
                    return Ok(page);
                }
                _ => {}
            }
            let mut page = self.demo.folder_page(folder, from, limit).await?;
            if self.stage == Stage::Search {
                page.changes
                    .retain(|c| !matches!(c, Change::New(m) if m.remote_id.ends_with("-c1")));
            }
            if let Stage::Body(_) = self.stage {
                page.changes = page.changes.into_iter().map(headers_only).collect();
            }
            if matches!(self.stage, Stage::Folders | Stage::BodyRetry) {
                // Leave time to observe cached rows while the foreground read is pending.
                tokio::time::sleep(Duration::from_millis(400)).await;
                let first_sent = self.stage == Stage::Folders
                    && folder == "SENT"
                    && from.is_none()
                    && !self.sent_opened.swap(true, Ordering::SeqCst);
                page.changes = page
                    .changes
                    .into_iter()
                    .filter_map(|change| {
                        let Change::New(m) = change else {
                            return Some(change);
                        };
                        if first_sent && m.remote_id.ends_with("-c1") {
                            return None;
                        }
                        let end = m
                            .raw
                            .windows(4)
                            .position(|w| w == b"\r\n\r\n")
                            .map_or(m.raw.len(), |n| n + 4);
                        Some(Change::Summary(RemoteSummary {
                            arrived: false,
                            remote_id: m.remote_id,
                            provider_thread: m.provider_thread,
                            folders: m.folders,
                            flags: m.flags,
                            received: m.received,
                            headers: m.raw[..end].to_vec(),
                            snippet: String::new(),
                            size: m.raw.len() as u64,
                        }))
                    })
                    .collect();
            }
            Ok(page)
        })
    }

    fn search<'a>(
        &'a self,
        query: &'a hyperbox_core::contract::query::Query,
        limit: usize,
        cursor: Option<&'a SyncCursor>,
        stored: &'a dyn hyperbox_core::contract::source::StoredMessages,
    ) -> BoxFuture<'a, Result<SearchPage>> {
        if self.stage != Stage::Search {
            return self.demo.search(query, limit, cursor, stored);
        }
        Box::pin(async move {
            tokio::time::sleep(SLOW).await;
            let receipt = query.clauses.iter().any(|c| matches!(&c.term, hyperbox_core::contract::query::Term::Text(word) if word == "receipt" || word == "paid"));
            let mut found = Vec::new();
            if receipt {
                for change in self.demo.sync(None, 200).await?.changes {
                    let Change::New(m) = change else { continue };
                    let end = m
                        .raw
                        .windows(4)
                        .position(|w| w == b"\r\n\r\n")
                        .map_or(m.raw.len(), |p| p + 4);
                    let headers = &m.raw[..end];
                    if String::from_utf8_lossy(headers).lines().any(|line| {
                        line.starts_with("Subject:") && line.to_lowercase().contains("receipt")
                    }) {
                        found.push(RemoteSummary {
                            arrived: false,
                            remote_id: m.remote_id,
                            provider_thread: m.provider_thread,
                            flags: m.flags,
                            received: m.received,
                            folders: m.folders,
                            headers: headers.to_vec(),
                            size: m.raw.len() as u64,
                            snippet: String::new(),
                        });
                    }
                }
            }
            let more = found.len() > limit;
            found.truncate(limit);
            let remote_ids = found
                .iter()
                .map(|m| m.remote_id.clone())
                .collect::<Vec<_>>();
            let known = stored.existing(&remote_ids).await?;
            found.retain(|m| !known.contains(&m.remote_id));
            Ok(SearchPage {
                remote_ids,
                messages: found,
                more,
                identity_state: None,
            })
        })
    }

    fn body<'a>(&'a self, remote_id: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        if let Stage::Body(end) = self.stage {
            return Box::pin(async move {
                match end {
                    BodyEnd::Slow => tokio::time::sleep(Duration::from_secs(6)).await,
                    BodyEnd::Offline => return Err(Error::Offline("demo: no network".into())),
                    BodyEnd::Failed => {
                        return Err(Error::Server {
                            message: "demo: cannot get this message".into(),
                            retry_after: None,
                        });
                    }
                    BodyEnd::Busy => {
                        return Err(Error::Server {
                            message: "demo: quota".into(),
                            retry_after: Some(60),
                        });
                    }
                    BodyEnd::Deleted => return Err(Error::NotFound("demo: deleted".into())),
                }
                self.demo.body(remote_id).await
            });
        }
        if self.stage == Stage::BodyRetry {
            match self.body_attempts.fetch_add(1, Ordering::Relaxed) {
                0 => return Box::pin(async { Err(Error::Offline("demo: no network".into())) }),
                1 => {
                    return Box::pin(async {
                        Err(Error::Server {
                            message: "demo: cannot get this message".into(),
                            retry_after: None,
                        })
                    });
                }
                _ => {}
            }
        }
        self.demo.body(remote_id)
    }

    fn prefetch_body<'a>(&'a self, remote_id: &'a str) -> BoxFuture<'a, Result<Vec<u8>>> {
        if matches!(self.stage, Stage::BodyRetry | Stage::Body(_)) {
            return Box::pin(async { Err(Error::Offline("demo: background offline".into())) });
        }
        self.body(remote_id)
    }

    fn attachment<'a>(
        &'a self,
        remote_id: &'a str,
        part: &'a str,
    ) -> BoxFuture<'a, Result<Vec<u8>>> {
        self.demo.attachment(remote_id, part)
    }

    fn fetch_attachment<'a>(
        &'a self,
        remote_id: &'a str,
        part: &'a str,
        priority: Priority,
        progress: &'a Progress,
    ) -> BoxFuture<'a, Result<Option<Vec<u8>>>> {
        if self.stage != Stage::SlowFiles {
            return self
                .demo
                .fetch_attachment(remote_id, part, priority, progress);
        }
        Box::pin(async move {
            let bytes = self.demo.attachment(remote_id, part).await?;
            let n = bytes.len() as u64;
            for step in 1..=40 {
                tokio::time::sleep(SLOW_FILE / 40).await;
                progress(n * step / 40, n);
            }
            Ok(Some(bytes))
        })
    }

    fn apply<'a>(&'a self, action: &'a Action) -> BoxFuture<'a, Result<Applied>> {
        self.demo.apply(action)
    }

    fn mirror_draft<'a>(
        &'a self,
        draft: &'a hyperbox_core::contract::source::DraftMirror,
        raw: Option<&'a [u8]>,
    ) -> BoxFuture<'a, Result<Option<String>>> {
        self.demo.mirror_draft(draft, raw)
    }

    fn append<'a>(
        &'a self,
        folder: &'a str,
        raw: &'a [u8],
        flags: Flags,
    ) -> BoxFuture<'a, Result<()>> {
        self.demo.append(folder, raw, flags)
    }
}

impl MailSubmission for Staged {
    fn send<'a>(
        &'a self,
        raw: &'a [u8],
        thread: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SentCopy>> {
        self.demo.send(raw, thread)
    }
}

/// A new Message as headers and its preview only: its body stays on the server.
fn headers_only(change: Change) -> Change {
    let Change::New(m) = change else {
        return change;
    };
    let end = m
        .raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map_or(m.raw.len(), |n| n + 4);
    let snippet = hyperbox_mime::parse(&m.raw, AccountId(0), &m.remote_id, None)
        .map(|(meta, _)| meta.snippet)
        .unwrap_or_default();
    Change::Summary(RemoteSummary {
        arrived: false,
        remote_id: m.remote_id,
        provider_thread: m.provider_thread,
        folders: m.folders,
        flags: m.flags,
        received: m.received,
        headers: m.raw[..end].to_vec(),
        snippet,
        size: m.raw.len() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_stages_parse() {
        assert_eq!(Stage::parse("busy"), Some(Stage::Busy));
        assert_eq!(Stage::parse("loading"), Some(Stage::Loading));
        assert_eq!(Stage::parse("Busy"), None);
        assert_eq!(Stage::parse(""), None);
    }

    #[tokio::test]
    async fn each_stage_syncs_as_it_says() {
        let busy = Staged::new(Stage::Busy, 1);
        assert!(matches!(
            busy.sync(None, 50).await,
            Err(Error::Server {
                retry_after: Some(60),
                ..
            })
        ));
        let retried = busy.sync(None, 50).await.unwrap();
        assert!(!retried.changes.is_empty(), "the next try gets the mail");
        let offline = Staged::new(Stage::Offline, 1).sync(None, 50).await;
        assert!(matches!(offline, Err(Error::Offline(_))));
        let empty = Staged::new(Stage::Empty, 1).sync(None, 50).await.unwrap();
        assert!(empty.changes.is_empty() && !empty.more);
        let paged = Staged::new(Stage::Paged, 1);
        let first = paged.sync(None, 200).await.unwrap();
        assert!(
            first.changes.len() == PAGED && first.more,
            "one page, and more to come"
        );
        let next = tokio::time::timeout(
            Duration::from_millis(50),
            paged.sync(Some(&first.cursor), 200),
        );
        assert!(next.await.is_err(), "the second page never comes");
        let loading = Staged::new(Stage::Loading, 1);
        let waited = tokio::time::timeout(Duration::from_millis(50), loading.sync(None, 50)).await;
        assert!(waited.is_err(), "a loading sync never answers");
    }
}
