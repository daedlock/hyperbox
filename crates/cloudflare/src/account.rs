//! What is in the person's Cloudflare account: each read of the set-up, and each change. A change
//! here is one call; `setup.rs` decides if it may be made.

use hyperbox_providers::cloudflare::is_label;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::address::is_domain;
use crate::api::{Api, checked, read};
use crate::dns::{Given, Record, Service};
use crate::error::{self, R2_OFF, Refusal};
use crate::worker;

/// The start of the key of each message (`services/mailbox/src/blobs.ts`).
const MESSAGES: &str = "mail/";
/// After the key of each message.
const AFTER_MESSAGES: &str = "mail/~";

/// A domain of the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Zone {
    pub id: String,
    pub name: String,
    /// Cloudflare answers for the domain's DNS.
    pub active: bool,
    pub account: String,
    pub account_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Worker {
    pub id: String,
    pub name: String,
    pub tags: Vec<String>,
    /// It has a version, and so its Durable Object class.
    pub deployed: bool,
    /// The names of what needs it: other Workers, queues, and domains. `None` when Cloudflare does
    /// not say.
    pub used_by: Option<Vec<String>>,
}

/// Email Sending for the domain.
#[derive(Debug, Default)]
pub(crate) struct Sending {
    pub on: bool,
    /// Of the domain in Email Sending, when it is on.
    pub id: Option<String>,
    /// Every record that Email Sending needs.
    pub needed: Vec<Record>,
    /// Cloudflare's codes for records that are in its way, or missing for a domain that is on.
    pub conflicts: Vec<String>,
}

/// Email Routing for the domain.
#[derive(Debug, Default)]
pub(crate) struct Routing {
    pub on: bool,
    pub needed: Vec<Record>,
}

/// A routing rule for one address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Rule {
    pub id: Option<String>,
    pub name: String,
    pub enabled: bool,
    /// The address in lower case; `None` for the catch-all.
    pub to: Option<String>,
    /// The Worker that gets the mail, when that is all the rule does.
    pub worker: Option<String>,
    /// The mail goes somewhere: it is not dropped.
    pub delivers: bool,
}

#[derive(Deserialize)]
struct WireZone {
    id: String,
    name: String,
    #[serde(default)]
    status: String,
    #[serde(default, rename = "type")]
    kind: Option<String>,
    account: WireAccount,
}

#[derive(Deserialize)]
struct WireAccount {
    id: String,
    #[serde(default)]
    name: Option<String>,
}

/// The domains that the token opens, or the one with this name.
pub(crate) async fn zones(api: &Api, name: Option<&str>) -> Result<Vec<Zone>, Refusal> {
    let query: Vec<(&str, &str)> = name.map(|n| ("name", n)).into_iter().collect();
    let zones: Vec<WireZone> = api.list(&["zones"], &query, 50).await?;
    let zones = zones.into_iter().map(|z| {
        Ok(Zone {
            id: checked(&z.id)?.to_owned(),
            name: z.name.to_ascii_lowercase(),
            // The DNS of a "partial" or "secondary" zone is at another service.
            active: z.status == "active" && z.kind.is_none_or(|k| k == "full"),
            account: checked(&z.account.id)?.to_owned(),
            account_name: z.account.name.unwrap_or_default(),
        })
    });
    // A name that no address can have is no domain to pick.
    Ok(zones
        .collect::<Result<Vec<_>, Refusal>>()?
        .into_iter()
        .filter(|z| is_domain(&z.name))
        .collect())
}

/// The user token is valid. An account's own token has another call for this, which needs the id of
/// the account first.
pub(crate) async fn token_works(api: &Api) -> Result<bool, Refusal> {
    let status: Value = api.get(&["user", "tokens", "verify"], &[]).await?;
    Ok(status["status"] == "active")
}

#[derive(Deserialize)]
struct WireWorker {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    tags: Option<Vec<String>>,
    #[serde(default)]
    deployed_on: Option<String>,
    #[serde(default)]
    references: Option<Value>,
}

/// The names in each list of what needs the Worker, without its own.
fn references(lists: &Value, own: &str) -> Option<Vec<String>> {
    let mut names = Vec::new();
    for (list, field) in [
        ("workers", "name"),
        ("domains", "hostname"),
        ("dispatch_namespace_outbounds", "worker_name"),
        ("durable_objects", "worker_name"),
        ("queues", "queue_name"),
    ] {
        for item in lists[list].as_array()? {
            names.push(item[field].as_str()?.to_owned());
        }
    }
    names.retain(|name| name != own);
    names.sort();
    names.dedup();
    Some(names)
}

fn worker_of(wire: Value) -> Result<Worker, Refusal> {
    let wire: WireWorker = read(wire)?;
    Ok(Worker {
        id: checked(&wire.id)?.to_owned(),
        tags: wire.tags.unwrap_or_default(),
        deployed: wire.deployed_on.is_some(),
        used_by: wire.references.and_then(|r| references(&r, &wire.name)),
        name: wire.name,
    })
}

fn or_none<T>(answer: Result<T, Refusal>) -> Result<Option<T>, Refusal> {
    match answer {
        Err(refusal) if refusal.missing() => Ok(None),
        answer => answer.map(Some),
    }
}

pub(crate) async fn worker(
    api: &Api,
    account: &str,
    name: &str,
) -> Result<Option<Worker>, Refusal> {
    let path = ["accounts", account, "workers", "workers", name];
    or_none(api.get(&path, &[]).await)?
        .map(worker_of)
        .transpose()
}

/// Every Worker of the account.
pub(crate) async fn workers(api: &Api, account: &str) -> Result<Vec<Worker>, Refusal> {
    let path = ["accounts", account, "workers", "workers"];
    let all: Vec<Value> = api.list(&path, &[], 50).await?;
    all.into_iter().map(worker_of).collect()
}

#[derive(Deserialize)]
struct WireSettings {
    #[serde(default)]
    bindings: Option<Vec<Value>>,
}

/// What the Worker `name` can use.
pub(crate) async fn bindings(api: &Api, account: &str, name: &str) -> Result<Vec<Value>, Refusal> {
    let path = ["accounts", account, "workers", "scripts", name, "settings"];
    let settings: Option<WireSettings> = or_none(api.get(&path, &[]).await)?;
    Ok(settings.and_then(|s| s.bindings).unwrap_or_default())
}

/// Makes the Worker without any code: from here on it holds the name and the marks. Its address
/// opens later ([`open_address`]): the account can have no `workers.dev` name yet.
pub(crate) async fn make_worker(
    api: &Api,
    account: &str,
    name: &str,
    tags: &[String],
) -> Result<(), Refusal> {
    let body = json!({
        "name": name,
        "tags": tags,
        "observability": { "enabled": true },
    });
    let path = ["accounts", account, "workers", "workers"];
    api.send(Method::POST, &path, body).await?;
    Ok(())
}

pub(crate) async fn tag_worker(
    api: &Api,
    account: &str,
    id: &str,
    tags: &[String],
) -> Result<(), Refusal> {
    let path = ["accounts", account, "workers", "workers", id];
    api.send(Method::PATCH, &path, json!({ "tags": tags }))
        .await?;
    Ok(())
}

/// Uploads a version of the Worker and puts it in use in one call. A Durable Object that is active
/// can run its older code for some minutes more: see [`use_version`].
pub(crate) async fn deploy(
    api: &Api,
    account: &str,
    id: &str,
    version: Value,
) -> Result<(), Refusal> {
    let path = ["accounts", account, "workers", "workers", id, "versions"];
    api.send_with(Method::POST, &path, &[("deploy", "true")], version)
        .await
        .map(drop)
}

/// Uploads a version of the Worker for [`use_version`]. Until then nothing runs it.
pub(crate) async fn upload(
    api: &Api,
    account: &str,
    id: &str,
    version: Value,
) -> Result<Version, Refusal> {
    let path = ["accounts", account, "workers", "workers", id, "versions"];
    version_of(api.send(Method::POST, &path, version).await?)
}

/// The version that was uploaded last, also when it is not in use.
pub(crate) const LATEST: &str = "latest";

/// A version of a Worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Version {
    pub id: String,
    /// All of it, as Cloudflare gives it. A secret has its name and no value.
    pub wire: Value,
}

fn version_of(wire: Value) -> Result<Version, Refusal> {
    let id = wire["id"].as_str().ok_or_else(error::unreadable)?;
    Ok(Version {
        id: checked(id)?.to_owned(),
        wire,
    })
}

/// `id` can be [`LATEST`].
pub(crate) async fn version(
    api: &Api,
    account: &str,
    worker: &str,
    id: &str,
) -> Result<Version, Refusal> {
    version_with(api, account, worker, id, &[]).await
}

async fn version_with(
    api: &Api,
    account: &str,
    worker: &str,
    id: &str,
    query: &[(&str, &str)],
) -> Result<Version, Refusal> {
    let path = [
        "accounts", account, "workers", "workers", worker, "versions", id,
    ];
    version_of(api.get(&path, query).await?)
}

#[derive(Deserialize)]
struct WireDeployments {
    deployments: Vec<WireDeployment>,
}

#[derive(Deserialize)]
struct WireDeployment {
    versions: Vec<WireShare>,
}

#[derive(Deserialize)]
struct WireShare {
    version_id: String,
}

/// The id of the version that is in use; `None` when the person lets two share the requests.
pub(crate) async fn in_use(
    api: &Api,
    account: &str,
    name: &str,
) -> Result<Option<String>, Refusal> {
    let path = [
        "accounts",
        account,
        "workers",
        "scripts",
        name,
        "deployments",
    ];
    let mut all: WireDeployments = api.get(&path, &[]).await?;
    if all.deployments.is_empty() {
        return Err(error::unreadable());
    }
    // The first one is the newest.
    match &all.deployments.swap_remove(0).versions[..] {
        [one] => Ok(Some(checked(&one.version_id)?.to_owned())),
        _ => Ok(None),
    }
}

/// Puts a version that is there in use, for each request and at once. Without the strategy, a Durable
/// Object that is active runs its older code for up to 5 minutes more, and a mailbox is active while
/// an app is connected (developers.cloudflare.com/durable-objects/deployments, 2026-12-23).
pub(crate) async fn use_version(
    api: &Api,
    account: &str,
    name: &str,
    version: &str,
) -> Result<(), Refusal> {
    let path = [
        "accounts",
        account,
        "workers",
        "scripts",
        name,
        "deployments",
    ];
    let body = json!({
        "strategy": "percentage",
        "versions": [{ "version_id": version, "percentage": 100 }],
        "code_update_strategy": { "mode": "immediate" },
    });
    api.send(Method::POST, &path, body).await?;
    Ok(())
}

/// Deletes the Worker with its Durable Object. Cloudflare does not do it without `force` when
/// something needs the Worker: look at [`Worker::used_by`] first.
pub(crate) async fn delete_worker(
    api: &Api,
    account: &str,
    worker: &Worker,
) -> Result<(), Refusal> {
    // A Worker without code is no script yet: the first call could say that nothing is there.
    let path = if worker.deployed {
        ["accounts", account, "workers", "scripts", &worker.name]
    } else {
        ["accounts", account, "workers", "workers", &worker.id]
    };
    api.delete(&path, &[("force", "true")]).await
}

/// Gives a Worker that is in use another password. Its code stays as it is.
pub(crate) async fn set_password(
    api: &Api,
    account: &str,
    worker: &Worker,
    password: &str,
) -> Result<(), Refusal> {
    let (used, latest) = tokio::join!(
        in_use(api, account, &worker.name),
        version(api, account, &worker.id, LATEST),
    );
    // After an update that went back, the latest version is not the one in use, and Cloudflare then
    // takes no secret (error 10215). So the version in use goes up again, with the new password.
    if let Some(used) = used?
        && used != latest?.id
    {
        let with_code = [("include", "modules")];
        let used = version_with(api, account, &worker.id, &used, &with_code).await?;
        let version = worker::with_password(&used, password);
        return deploy(api, account, &worker.id, version).await;
    }
    let path = [
        "accounts",
        account,
        "workers",
        "scripts",
        &worker.name,
        "secrets",
    ];
    let body = json!({ "type": "secret_text", "name": worker::PASSWORD, "text": password });
    api.send(Method::PUT, &path, body).await?;
    Ok(())
}

/// Opens the Worker's address on `workers.dev`.
pub(crate) async fn open_address(api: &Api, account: &str, name: &str) -> Result<(), Refusal> {
    let path = ["accounts", account, "workers", "scripts", name, "subdomain"];
    let body = json!({ "enabled": true, "previews_enabled": false });
    api.send(Method::POST, &path, body).await?;
    Ok(())
}

#[derive(Deserialize)]
struct WireSubdomain {
    #[serde(default)]
    subdomain: Option<String>,
}

/// The account's name on `workers.dev`, when it has one.
pub(crate) async fn workers_dev(api: &Api, account: &str) -> Result<Option<String>, Refusal> {
    let path = ["accounts", account, "workers", "subdomain"];
    let wire = or_none(api.get::<Option<WireSubdomain>>(&path, &[]).await)?.flatten();
    match wire.and_then(|w| w.subdomain).filter(|s| !s.is_empty()) {
        Some(name) if !is_label(&name) => Err(error::unreadable()),
        name => Ok(name),
    }
}

/// Only for an account without one: for another, this changes the address of all its Workers.
pub(crate) async fn make_workers_dev(api: &Api, account: &str, name: &str) -> Result<(), Refusal> {
    let path = ["accounts", account, "workers", "subdomain"];
    api.send(Method::PUT, &path, json!({ "subdomain": name }))
        .await?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bucket {
    Missing,
    There,
    /// The account has no R2 subscription.
    Off,
}

#[derive(Deserialize)]
struct WireBuckets {
    buckets: Vec<Named>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

pub(crate) async fn bucket(api: &Api, account: &str, name: &str) -> Result<Bucket, Refusal> {
    let path = ["accounts", account, "r2", "buckets"];
    let query = [("name_contains", name), ("per_page", "1000")];
    match api.get::<WireBuckets>(&path, &query).await {
        Ok(list) if list.buckets.iter().any(|b| b.name == name) => Ok(Bucket::There),
        Ok(_) => Ok(Bucket::Missing),
        Err(refusal) if refusal.is(R2_OFF) => Ok(Bucket::Off),
        Err(refusal) => Err(refusal),
    }
}

pub(crate) async fn make_bucket(api: &Api, account: &str, name: &str) -> Result<(), Refusal> {
    let path = ["accounts", account, "r2", "buckets"];
    api.send(Method::POST, &path, json!({ "name": name }))
        .await?;
    Ok(())
}

/// `Refusal` with [`BUCKET_NOT_EMPTY`](error::BUCKET_NOT_EMPTY) while an object is there.
pub(crate) async fn delete_bucket(api: &Api, account: &str, name: &str) -> Result<(), Refusal> {
    let path = ["accounts", account, "r2", "buckets", name];
    api.delete(&path, &[]).await
}

/// The mail of a mailbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct MailSize {
    pub messages: u64,
    pub bytes: u64,
    /// Else there are more: Hyperbox did not count all of them.
    pub whole: bool,
}

#[derive(Deserialize)]
struct WireObject {
    key: String,
    #[serde(default)]
    size: u64,
}

/// The key of a message, as `isObjectKey` in `services/mailbox/src/blobs.ts`.
fn is_message(key: &str) -> bool {
    let is_part = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-');
    let blob = key.strip_prefix(MESSAGES);
    blob.is_some_and(|blob| blob.len() == 36 && blob.bytes().all(is_part))
}

/// The bucket has an object that is not a message. The keys have an order, so this sees each one
/// before and after the messages. One between them is seen in the first 1,000 objects only: the
/// Worker does not delete it, and then the bucket stays.
pub(crate) async fn has_other_files(
    api: &Api,
    account: &str,
    bucket: &str,
) -> Result<bool, Refusal> {
    let path = ["accounts", account, "r2", "buckets", bucket, "objects"];
    let after = [("per_page", "1"), ("start_after", AFTER_MESSAGES)];
    let (first, after) = tokio::join!(
        api.page::<WireObject>(&path, &[("per_page", "1000")]),
        api.page::<WireObject>(&path, &after),
    );
    Ok(!first?.0.iter().all(|o| is_message(&o.key)) || !after?.0.is_empty())
}

/// The messages in a bucket. A large bucket is not read to its end.
pub(crate) async fn count(
    api: &Api,
    account: &str,
    bucket: &str,
    most_pages: usize,
) -> Result<MailSize, Refusal> {
    let path = ["accounts", account, "r2", "buckets", bucket, "objects"];
    let mut size = MailSize::default();
    let mut cursor = None::<String>;
    for _ in 0..most_pages {
        let mut query = vec![("prefix", MESSAGES), ("per_page", "1000")];
        query.extend(cursor.as_deref().map(|c| ("cursor", c)));
        let (page, next): (Vec<WireObject>, _) = api.page(&path, &query).await?;
        size.messages += page.len() as u64;
        size.bytes = page
            .iter()
            .fold(size.bytes, |sum, o| sum.saturating_add(o.size));
        size.whole = next.is_none();
        if size.whole {
            break;
        }
        cursor = next;
    }
    Ok(size)
}

#[derive(Deserialize)]
struct WireLimits {
    recipient_mode: String,
}

/// The account may send to anybody. On the Workers Free plan it is only to its own verified
/// addresses.
pub(crate) async fn sends_to_anybody(api: &Api, account: &str) -> Result<bool, Refusal> {
    let path = ["accounts", account, "email", "sending", "limits"];
    let limits: WireLimits = api.get(&path, &[]).await?;
    Ok(limits.recipient_mode == "arbitrary")
}

/// In one order: Cloudflare promises none, and two plans of the same state are equal.
fn records(given: Vec<Given>, domain: &str) -> Vec<Record> {
    let mut records: Vec<Record> = given.into_iter().map(|g| g.record(domain)).collect();
    records.sort();
    records
}

pub(crate) async fn dns(api: &Api, zone: &Zone) -> Result<Vec<Record>, Refusal> {
    let given = api
        .list(&["zones", &zone.id, "dns_records"], &[], 1000)
        .await?;
    Ok(records(given, &zone.name))
}

/// The records with their ids, for a change of one.
pub(crate) async fn dns_with_ids(api: &Api, zone: &Zone) -> Result<Vec<(String, Record)>, Refusal> {
    let given: Vec<Value> = api
        .list(&["zones", &zone.id, "dns_records"], &[], 1000)
        .await?;
    given
        .into_iter()
        .map(|wire| {
            let id = wire["id"].as_str().ok_or_else(error::unreadable)?;
            let id = checked(id)?.to_owned();
            Ok((id, read::<Given>(wire)?.record(&zone.name)))
        })
        .collect()
}

pub(crate) async fn delete_record(api: &Api, zone: &Zone, id: &str) -> Result<(), Refusal> {
    api.delete(&["zones", &zone.id, "dns_records", id], &[])
        .await
}

/// The shortest read of the domain's records.
pub(crate) async fn opens_dns(api: &Api, zone: &Zone) -> Result<(), Refusal> {
    let path = ["zones", &zone.id, "dns_records"];
    api.get::<Value>(&path, &[("per_page", "5")])
        .await
        .map(drop)
}

pub(crate) async fn add_text(api: &Api, zone: &Zone, record: &Record) -> Result<(), Refusal> {
    let body = json!({
        "type": "TXT",
        "name": record.name,
        // Cloudflare keeps the text of a TXT record with its quotes.
        "content": format!("\"{}\"", record.content),
        "ttl": 1,
    });
    add_record(api, zone, body).await
}

pub(crate) async fn add_service(api: &Api, zone: &Zone, service: &Service) -> Result<(), Refusal> {
    add_record(api, zone, service_body(service)).await
}

/// Puts `service` in the place of the record `id`.
pub(crate) async fn change_service(
    api: &Api,
    zone: &Zone,
    id: &str,
    service: &Service,
) -> Result<(), Refusal> {
    let path = ["zones", &zone.id, "dns_records", id];
    api.send(Method::PUT, &path, service_body(service)).await?;
    Ok(())
}

/// Cloudflare takes the parts of an SRV record, and gives its text itself.
fn service_body(service: &Service) -> Value {
    json!({
        "type": "SRV",
        "name": service.name,
        "data": {
            "priority": service.priority,
            "weight": service.weight,
            "port": service.port,
            "target": service.target,
        },
        "ttl": 1,
    })
}

async fn add_record(api: &Api, zone: &Zone, body: Value) -> Result<(), Refusal> {
    let path = ["zones", &zone.id, "dns_records"];
    api.send(Method::POST, &path, body).await?;
    Ok(())
}

#[derive(Deserialize)]
struct WireSending {
    name: String,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    tag: Option<String>,
}

#[derive(Deserialize)]
struct WirePreview {
    #[serde(default)]
    records: Option<Vec<Given>>,
    #[serde(default)]
    errors: Option<Vec<WireIssue>>,
}

#[derive(Deserialize)]
struct WireIssue {
    code: String,
}

/// If the domain can send, and what Cloudflare would add for it. The preview changes nothing.
pub(crate) async fn sending(api: &Api, zone: &Zone) -> Result<Sending, Refusal> {
    let path = ["zones", &zone.id, "email", "sending", "subdomains"];
    let preview_path = [&path[..], &["preview"]].concat();
    let (domains, preview) = tokio::join!(
        api.get::<Vec<WireSending>>(&path, &[]),
        api.send(Method::POST, &preview_path, json!({ "name": zone.name })),
    );
    let ours = domains?
        .into_iter()
        .find(|d| d.enabled && d.name.eq_ignore_ascii_case(&zone.name));
    let on = ours.is_some();
    let preview: WirePreview = read(preview?)?;
    let mut conflicts: Vec<String> = preview
        .errors
        .into_iter()
        .flatten()
        .map(|issue| issue.code)
        // A domain without DMARC sends; a domain that is not on yet has none of its records.
        .filter(|code| code != "dmarc.missing" && (on || !code.ends_with(".missing")))
        .map(|code| {
            if is_plain(&code) {
                code
            } else {
                "unknown".into()
            }
        })
        .collect();
    conflicts.sort();
    conflicts.dedup();
    Ok(Sending {
        on,
        id: ours.and_then(|d| d.tag),
        needed: records(preview.records.unwrap_or_default(), &zone.name),
        conflicts,
    })
}

/// A code that is shown holds nothing that a server chose freely.
fn is_plain(code: &str) -> bool {
    (1..=64).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
}

pub(crate) async fn add_sending(api: &Api, zone: &Zone) -> Result<(), Refusal> {
    let path = ["zones", &zone.id, "email", "sending", "subdomains"];
    api.send(Method::POST, &path, json!({ "name": zone.name }))
        .await?;
    Ok(())
}

/// Turns Email Sending off for the domain; Cloudflare takes its records away, but not DMARC.
pub(crate) async fn delete_sending(api: &Api, zone: &Zone, id: &str) -> Result<(), Refusal> {
    let id = checked(id)?;
    let path = ["zones", &zone.id, "email", "sending", "subdomains", id];
    api.delete(&path, &[]).await
}

#[derive(Deserialize)]
struct WireRouting {
    #[serde(default)]
    enabled: bool,
}

/// The records that Email Routing needs: a list, or, in Cloudflare's older form, an object.
#[derive(Deserialize)]
#[serde(untagged)]
enum WireNeeded {
    List(Vec<Given>),
    Object { record: Vec<Given> },
}

pub(crate) async fn routing(api: &Api, zone: &Zone) -> Result<Routing, Refusal> {
    let path = ["zones", &zone.id, "email", "routing"];
    let needed_path = [&path[..], &["dns"]].concat();
    let (state, needed) = tokio::join!(
        api.get::<WireRouting>(&path, &[]),
        api.get(&needed_path, &[]),
    );
    let state = or_none(state)?;
    let needed = match needed? {
        WireNeeded::List(list) | WireNeeded::Object { record: list } => list,
    };
    Ok(Routing {
        on: state.is_some_and(|s| s.enabled),
        needed: records(needed, &zone.name),
    })
}

/// Turns Email Routing on; Cloudflare adds its records.
pub(crate) async fn add_routing(api: &Api, zone: &Zone) -> Result<(), Refusal> {
    let path = ["zones", &zone.id, "email", "routing", "dns"];
    api.send(Method::POST, &path, json!({})).await?;
    Ok(())
}

/// Turns Email Routing off. Cloudflare takes its records away, also one that the person changed so
/// that it leads to another service.
pub(crate) async fn delete_routing(api: &Api, zone: &Zone) -> Result<(), Refusal> {
    let path = ["zones", &zone.id, "email", "routing", "dns"];
    api.send(Method::DELETE, &path, json!({})).await?;
    Ok(())
}

#[derive(Deserialize)]
struct WireRule {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default = "on")]
    enabled: bool,
    #[serde(default)]
    matchers: Vec<WireMatcher>,
    #[serde(default)]
    actions: Vec<WireAction>,
}

/// A rule is on unless it says that it is not.
fn on() -> bool {
    true
}

#[derive(Deserialize)]
struct WireMatcher {
    #[serde(default)]
    value: Option<String>,
}

#[derive(Deserialize)]
struct WireAction {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    value: Option<Vec<String>>,
}

pub(crate) async fn rules(api: &Api, zone: &Zone) -> Result<Vec<Rule>, Refusal> {
    let path = ["zones", &zone.id, "email", "routing", "rules"];
    let rules: Vec<WireRule> = api.list(&path, &[], 50).await?;
    Ok(rules
        .into_iter()
        .map(|rule| Rule {
            id: rule.id,
            name: rule.name.unwrap_or_default(),
            enabled: rule.enabled,
            delivers: rule.actions.iter().any(|a| a.kind != "drop"),
            to: rule
                .matchers
                .into_iter()
                .find_map(|m| m.value)
                .map(|to| to.to_ascii_lowercase()),
            worker: match <[WireAction; 1]>::try_from(rule.actions) {
                Ok([action]) if action.kind == "worker" => {
                    action.value.unwrap_or_default().into_iter().next()
                }
                _ => None,
            },
        })
        .collect())
}

/// The mail of `address` goes to the Worker `name` from now on.
pub(crate) async fn add_rule(
    api: &Api,
    zone: &Zone,
    name: &str,
    address: &str,
) -> Result<(), Refusal> {
    let body = json!({
        "name": name,
        "enabled": true,
        "matchers": [{ "type": "literal", "field": "to", "value": address }],
        "actions": [{ "type": "worker", "value": [name] }],
    });
    let path = ["zones", &zone.id, "email", "routing", "rules"];
    api.send(Method::POST, &path, body).await?;
    Ok(())
}

pub(crate) async fn delete_rule(api: &Api, zone: &Zone, id: &str) -> Result<(), Refusal> {
    let id = checked(id)?;
    let path = ["zones", &zone.id, "email", "routing", "rules", id];
    api.delete(&path, &[]).await
}
