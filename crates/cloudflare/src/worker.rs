//! The mailbox Worker that this app carries: `services/mailbox`, built by its `build.ts`.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::account::Version;
use crate::api::checked;

const BUILT: &str = include_str!("../data/mailbox-worker.json");
const ADDRESS: &str = "MAILBOX_ADDRESS";
/// The secret with the password of the mailbox.
pub(crate) const PASSWORD: &str = "MAILBOX_PASSWORD";
/// Only an upload for a removal has it: the Worker then deletes the mail when it is asked to.
const REMOVAL: &str = "MAILBOX_REMOVAL";
/// The tag of a version that an update uploaded. The version of the mailbox and the id of what ran
/// before it follow: from it the next update knows where one that was interrupted can go back to.
const UPDATED: &str = "hyperbox-mailbox=";
/// Settings of a version that the person can have changed on Cloudflare's page.
const KEPT: [&str; 3] = ["compatibility_flags", "limits", "placement"];

#[derive(Deserialize)]
struct Built {
    version: u32,
    main_module: String,
    compatibility_date: String,
    migrations: Vec<Migration>,
    modules: Vec<Module>,
}

#[derive(Deserialize)]
struct Migration {
    tag: String,
    new_sqlite_classes: Vec<String>,
}

#[derive(Deserialize)]
struct Module {
    name: String,
    text: String,
}

fn built() -> Built {
    serde_json::from_str(BUILT).expect("the built Worker is JSON")
}

/// The version of the mailbox that this app carries.
pub fn built_version() -> u32 {
    built().version
}

/// The code, without any bindings.
fn code(built: &Built) -> Value {
    let modules: Vec<Value> = built
        .modules
        .iter()
        .map(|m| {
            json!({
                "name": m.name,
                "content_type": "application/javascript+module",
                "content_base64": STANDARD.encode(&m.text),
            })
        })
        .collect();
    json!({
        "main_module": built.main_module,
        "compatibility_date": built.compatibility_date,
        "modules": modules,
    })
}

fn bindings(name: &str, address: &str, password: &str) -> Vec<Value> {
    vec![
        json!({ "type": "r2_bucket", "name": "MAIL", "bucket_name": name }),
        json!({ "type": "durable_object_namespace", "name": "BOX", "class_name": "Mailbox" }),
        json!({ "type": "send_email", "name": "EMAIL" }),
        json!({ "type": "plain_text", "name": ADDRESS, "text": address }),
        json!({ "type": "secret_text", "name": PASSWORD, "text": password }),
    ]
}

/// The first version of the Worker `name`, which also makes its Durable Object class. A second
/// upload with the same migration is an error, so a Worker that has a version never gets this.
pub(crate) fn first_version(name: &str, address: &str, password: &str) -> Value {
    let built = built();
    let classes: Vec<&String> = built
        .migrations
        .iter()
        .flat_map(|m| &m.new_sqlite_classes)
        .collect();
    let mut version = code(&built);
    version["bindings"] = json!(bindings(name, address, password));
    version["migrations"] = json!({
        "new_tag": built.migrations.last().map(|m| &m.tag),
        "new_sqlite_classes": classes,
    });
    version
}

/// The new code for a mailbox in use. `used` is its version now, `from` is where Cloudflare takes
/// each binding from: also the password, which Hyperbox does not see, and what the person added.
/// `before` is the version to go back to.
pub(crate) fn next_version(used: &Version, from: &str, before: &str) -> Value {
    let built = built();
    let mut version = code(&built);
    version["bindings"] = json!(inherited(used, from));
    version["annotations"] = json!({
        "workers/message": format!("Hyperbox mailbox, version {}", built.version),
        "workers/tag": format!("{UPDATED}{}:{before}", built.version),
    });
    keep(&mut version, used, &KEPT);
    version
}

/// `used` once more, with another password: its own code, and everything else as it is. `used` must
/// have its modules.
pub(crate) fn with_password(used: &Version, password: &str) -> Value {
    let mut all = inherited(used, &used.id);
    all.retain(|b| b["name"] != PASSWORD);
    all.push(json!({ "type": "secret_text", "name": PASSWORD, "text": password }));
    let mut version = json!({ "bindings": all });
    keep(
        &mut version,
        used,
        &["main_module", "compatibility_date", "modules"],
    );
    keep(&mut version, used, &KEPT);
    version
}

/// Each binding of `used`, for Cloudflare to copy from the version `from`.
fn inherited(used: &Version, from: &str) -> Vec<Value> {
    let there = used.wire["bindings"].as_array().into_iter().flatten();
    // Cloudflare refuses the upload when one of ours is not there.
    let ours = bindings("", "", "");
    let mut names: Vec<&str> = there
        .chain(&ours)
        .filter_map(|b| b["name"].as_str())
        .collect();
    names.sort_unstable();
    names.dedup();
    let inherits = |name| json!({ "type": "inherit", "name": name, "version_id": from });
    names.into_iter().map(inherits).collect()
}

fn keep(version: &mut Value, used: &Version, settings: &[&str]) {
    for setting in settings {
        if !used.wire[setting].is_null() {
            version[setting] = used.wire[setting].clone();
        }
    }
}

/// What an update wrote on the version that it uploaded: the version of the mailbox, and the id of
/// what ran before.
pub(crate) fn updated(version: &Version) -> Option<(u32, &str)> {
    let tag = version.wire["annotations"]["workers/tag"].as_str()?;
    let (version, before) = tag.strip_prefix(UPDATED)?.split_once(':')?;
    Some((version.parse().ok()?, checked(before).ok()?))
}

/// The code that deletes the mail. It has a new password, so nobody but the removal reaches it.
pub(crate) fn removal_version(name: &str, address: &str, password: &str) -> Value {
    let mut all = bindings(name, address, password);
    all.push(json!({ "type": "plain_text", "name": REMOVAL, "text": "yes" }));
    let mut version = code(&built());
    version["bindings"] = json!(all);
    version
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_version_has_each_module_and_makes_the_class_that_is_bound() {
        let version = first_version("hyperbox-mail-1", "me@example.com", "secret");
        let modules = version["modules"].as_array().unwrap();
        let main = modules
            .iter()
            .find(|m| m["name"] == version["main_module"])
            .expect("the main module is there");
        let text = STANDARD
            .decode(main["content_base64"].as_str().unwrap())
            .unwrap();
        assert!(String::from_utf8(text).unwrap().contains("export default"));
        let class = &version["bindings"][1]["class_name"];
        assert_eq!(version["migrations"]["new_sqlite_classes"], json!([class]));
        assert!(version["migrations"]["new_tag"].is_string());
    }

    /// The Worker reads its bindings by these names.
    #[test]
    fn the_bindings_have_the_names_that_the_worker_reads() {
        let code: String = built().modules.iter().map(|m| m.text.as_str()).collect();
        let version = removal_version("n", "a", "p");
        for binding in version["bindings"].as_array().unwrap() {
            let name = binding["name"].as_str().unwrap();
            assert!(code.contains(&format!("env.{name}")), "{name}");
        }
    }

    /// An update and a removal upload no migration: the class is there. A second migration needs
    /// more: `next_version` must then upload the ones that the mailbox does not have, and the version
    /// before it cannot come back.
    #[test]
    fn there_is_one_migration_and_only_the_first_version_has_it() {
        assert_eq!(built().migrations.len(), 1);
        let used = Version {
            id: "v".into(),
            wire: json!({}),
        };
        for version in [
            next_version(&used, "latest", "v"),
            removal_version("n", "a", "p"),
        ] {
            assert!(version["migrations"].is_null());
        }
    }

    #[test]
    fn a_new_version_keeps_what_the_person_set_and_sees_no_password() {
        let used = Version {
            id: "v".into(),
            wire: json!({
                "bindings": [
                    { "type": "kv_namespace", "name": "MINE", "namespace_id": "1" },
                    { "type": "secret_text", "name": PASSWORD },
                ],
                "limits": { "cpu_ms": 100 },
                "compatibility_date": "2020-01-01",
            }),
        };
        let version = next_version(&used, "latest", "the-version-before");
        let all = version["bindings"].as_array().unwrap();
        let names: Vec<_> = all.iter().map(|b| b["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["BOX", "EMAIL", "MAIL", ADDRESS, PASSWORD, "MINE"]);
        for binding in all {
            let expected =
                json!({ "type": "inherit", "name": binding["name"], "version_id": "latest" });
            assert_eq!(*binding, expected);
        }
        assert_eq!(version["limits"]["cpu_ms"], 100);
        assert_ne!(version["compatibility_date"], "2020-01-01");
        // The next look at this version finds the way back.
        let uploaded = Version {
            id: "w".into(),
            wire: version,
        };
        assert_eq!(
            updated(&uploaded),
            Some((built_version(), "the-version-before"))
        );
        assert_eq!(updated(&used), None);
    }
}
