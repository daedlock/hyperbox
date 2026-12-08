//! Exports (docs/adr/0027): the mail of the account on this computer (mbox, Maildir or `.eml`),
//! every calendar (ICS), "People you mail" (vCard 3.0), the account list, and "Export
//! everything". Each runs on a thread of its own and writes into a new folder or a new file in
//! the folder the person picked: it never replaces a file, and every file is written whole under
//! a temporary name first. A new folder is written as "<name> (not complete)" and gets its name
//! only when all of it is written, so an export that fails or is cut never looks complete.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use hyperbox_core::contract::model::{Account, MailBackend, ProfileId, SubmitBackend};
use hyperbox_core::contract::store::{ObjectCopy, Store};
use hyperbox_migrate::accounts_list::{Listed, ListedKind};
use hyperbox_migrate::vcard::Person;
use hyperbox_migrate::{
    EmlWriter, MailWriter, MaildirWriter, MboxWriter, layout, rename_new, safe_name, write_new,
};

use super::run::{FreeSpace, size_text};
use crate::service::{MissingMessage, Service};

/// The mail formats of an export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Mbox,
    Maildir,
    Eml,
}

impl Format {
    pub(crate) fn parse(text: &str) -> Option<Format> {
        match text {
            "mbox" => Some(Format::Mbox),
            "maildir" => Some(Format::Maildir),
            "eml" => Some(Format::Eml),
            _ => None,
        }
    }
}

/// What to export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum What {
    Mail(Format),
    Calendars,
    People,
    Accounts,
    Everything,
}

impl What {
    pub(crate) fn key(self) -> &'static str {
        match self {
            What::Mail(_) => "mail",
            What::Calendars => "calendars",
            What::People => "people",
            What::Accounts => "accounts",
            What::Everything => "everything",
        }
    }
}

/// What an export wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Exported {
    /// The new folder or file.
    pub path: PathBuf,
    /// Messages, events, people or accounts written.
    pub count: usize,
    /// Messages whose file is gone: the export went on without them.
    pub missing: Vec<MissingMessage>,
    /// Events that did not write (a time or a rule that does not parse).
    pub skipped: usize,
}

/// A page of the mail on this computer, for the export.
const PAGE: u32 = 200;

/// The context of one export.
pub(crate) struct Exporter {
    pub service: &'static Service,
    pub free: FreeSpace,
    /// `YYYY-MM-DD`, for the names of new folders.
    pub today: String,
}

impl Exporter {
    /// Writes `what` into the folder `into`. Blocks on the disk and the store: call it on a
    /// thread of its own. `Err` holds a message for people.
    pub(crate) fn export(&self, what: What, into: &Path) -> Result<Exported, String> {
        let meta = std::fs::metadata(into)
            .map_err(|_| "Hyperbox cannot open this folder. Pick another folder.".to_owned())?;
        if !meta.is_dir() {
            return Err("This is not a folder. Pick a folder.".into());
        }
        match what {
            What::Mail(format) => {
                let account = self.local_account()?.ok_or_else(|| {
                    "Hyperbox keeps no mail on this computer to export.".to_owned()
                })?;
                self.check_space(into, self.local_bytes())?;
                let dir = NewFolder::begin(into, &format!("Hyperbox mail {}", self.today))?;
                let (count, missing) = self.mail(account, format, &dir.temp)?;
                Ok(Exported {
                    path: dir.finish()?,
                    count,
                    missing,
                    skipped: 0,
                })
            }
            What::Calendars => {
                let dir = NewFolder::begin(into, &format!("Hyperbox calendars {}", self.today))?;
                let (count, skipped) = self.calendars(&dir.temp)?;
                Ok(Exported {
                    path: dir.finish()?,
                    count,
                    skipped,
                    ..Exported::default()
                })
            }
            What::People => {
                let (text, count) = self.people()?;
                let path = new_file(into, "People you mail", "vcf", text.as_bytes())?;
                Ok(Exported {
                    path,
                    count,
                    ..Exported::default()
                })
            }
            What::Accounts => {
                let (text, count) = self.accounts();
                let path = new_file(into, "Accounts", "txt", text.as_bytes())?;
                Ok(Exported {
                    path,
                    count,
                    ..Exported::default()
                })
            }
            What::Everything => self.everything(into),
        }
    }

    /// One folder "Hyperbox export YYYY-MM-DD" with the names of `hyperbox_migrate::layout`
    /// and the README that names them.
    fn everything(&self, into: &Path) -> Result<Exported, String> {
        let account = self.local_account()?;
        if account.is_some() {
            self.check_space(into, self.local_bytes())?;
        }
        let folder = NewFolder::begin(into, &format!("Hyperbox export {}", self.today))?;
        let dir = folder.temp.clone();
        let mut done = Exported::default();
        if let Some(account) = account {
            let (count, missing) = self.mail(account, Format::Mbox, &dir.join(layout::MAIL))?;
            done.count += count;
            done.missing = missing;
        }
        let calendars = dir.join(layout::CALENDARS);
        std::fs::create_dir(&calendars).map_err(|e| failed(&calendars, &e))?;
        let (events, skipped) = self.calendars(&calendars)?;
        done.count += events;
        done.skipped = skipped;
        let (people, _) = self.people()?;
        write(&dir.join(layout::PEOPLE), people.as_bytes())?;
        let (accounts, _) = self.accounts();
        write(&dir.join(layout::ACCOUNTS), accounts.as_bytes())?;
        write(
            &dir.join(layout::README),
            hyperbox_migrate::readme::write().as_bytes(),
        )?;
        done.path = folder.finish()?;
        Ok(done)
    }

    fn local_account(&self) -> Result<Option<hyperbox_core::contract::model::AccountId>, String> {
        self.service
            .block_on(self.service.local_account(false))
            .map_err(|e| not_read("the account on this computer", e))
    }

    /// The bytes of the files of the mail on this computer.
    fn local_bytes(&self) -> u64 {
        self.service
            .data_dir()
            .map_or(0, |data| super::folder_bytes(&data.join("local-mail")))
    }

    /// An error when the disk under `dir` does not hold `needed` bytes and 10% more.
    fn check_space(&self, dir: &Path, needed: u64) -> Result<(), String> {
        let free = (self.free)(dir).unwrap_or(u64::MAX);
        if needed.saturating_add(needed / 10) > free {
            return Err(format!(
                "This export needs {} free on that disk. Make space, or pick another folder.",
                size_text(needed + needed / 10)
            ));
        }
        Ok(())
    }

    /// Writes the mail of the account on this computer into `dir`, page by page.
    fn mail(
        &self,
        account: hyperbox_core::contract::model::AccountId,
        format: Format,
        dir: &Path,
    ) -> Result<(usize, Vec<MissingMessage>), String> {
        let make = match format {
            Format::Mbox => MboxWriter::create(dir).map(|w| Box::new(w) as Box<dyn MailWriter>),
            Format::Maildir => MaildirWriter::create(dir).map(|w| Box::new(w) as _),
            Format::Eml => EmlWriter::create(dir).map(|w| Box::new(w) as _),
        };
        let mut writer = make.map_err(|e| failed(dir, &e))?;
        let (mut count, mut missing) = (0, Vec::new());
        let mut from = None;
        loop {
            let page = self
                .service
                .block_on(self.service.local_messages(account, from, PAGE))
                .map_err(|e| not_read("the mail on this computer", e))?;
            for message in &page.messages {
                writer
                    .add(&message.folder, &message.raw, message.flags)
                    .map_err(|e| failed(dir, &e))?;
                count += 1;
            }
            missing.extend(page.missing);
            match page.next {
                Some(next) => from = Some(next),
                None => break,
            }
        }
        writer.finish().map_err(|e| failed(dir, &e))?;
        Ok((count, missing))
    }

    /// One `.ics` file per calendar in `dir`. A CalDAV event keeps the iCalendar text the
    /// server gave; another is written from its stored fields. Returns the events written and
    /// the ones that did not write.
    fn calendars(&self, dir: &Path) -> Result<(usize, usize), String> {
        let accounts: HashMap<_, _> = self
            .service
            .accounts()
            .into_iter()
            .map(|a| (a.id, a.name))
            .collect();
        let files = self
            .service
            .block_on(self.service.calendar_read(move |store| {
                let mut files = Vec::new();
                for calendar in store.calendars()? {
                    let mut objects = Vec::new();
                    let mut failed = 0;
                    for uid in store.calendar_uids(calendar.id)? {
                        let Some((info, items)) =
                            store.calendar_object(calendar.id, &uid, ObjectCopy::Local)?
                        else {
                            continue;
                        };
                        match info.raw {
                            Some(raw) => objects.push(raw),
                            None => {
                                let (written, bad) = hyperbox_migrate::ics::from_items(&items);
                                objects.extend(written);
                                failed += bad;
                            }
                        }
                    }
                    files.push((calendar.name, calendar.account, objects, failed));
                }
                Ok(files)
            }))
            .map_err(|e| not_read("the calendars", e))?;
        let mut names: BTreeMap<String, usize> = BTreeMap::new();
        for (name, _, _, _) in &files {
            *names.entry(name.to_lowercase()).or_default() += 1;
        }
        let (mut count, mut skipped) = (0, 0);
        for (name, account, objects, failed) in files {
            // Two calendars of one name ("Calendar" of two accounts) carry their account's name.
            let stem = match (names.get(&name.to_lowercase()), accounts.get(&account)) {
                (Some(n), Some(owner)) if *n > 1 => format!("{name} ({owner})"),
                _ => name.clone(),
            };
            let joined = hyperbox_migrate::ics::join(Some(&name), &objects);
            count += objects.len() - joined.skipped;
            skipped += failed + joined.skipped;
            new_file(dir, &stem, "ics", joined.text.as_bytes())?;
        }
        Ok((count, skipped))
    }

    /// "People you mail" as vCard text, and how many.
    fn people(&self) -> Result<(String, usize), String> {
        let people = people(self.service)?;
        Ok((hyperbox_migrate::vcard::write(&people), people.len()))
    }

    /// The account list, with no secret.
    fn accounts(&self) -> (String, usize) {
        let listed: Vec<Listed> = self.service.accounts().iter().map(listed).collect();
        (
            hyperbox_migrate::accounts_list::write(&listed),
            listed.len(),
        )
    }
}

/// "People you mail": everyone Hyperbox knows from the mail, one card per address, with the name
/// used most, in name order. Empty in the demo, whose store is in memory. Blocks on the store.
pub(crate) fn people(service: &Service) -> Result<Vec<Person>, String> {
        let own = crate::compose::sender::own_addresses(&service.accounts());
        let now = service.now.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64)
        });
        let found = service
            .block_on(service.store_read(move |store| store.correspondents(&own, now)))
            .transpose()
            .map_err(|e| not_read("the people you mail", e))?
            .unwrap_or_default();
        let mut by_address: BTreeMap<String, (Person, u32)> = BTreeMap::new();
        for c in found {
            let key = c.email.trim().to_lowercase();
            if key.is_empty() {
                continue;
            }
            let used = c.sent + c.received;
            let entry = by_address.entry(key).or_insert_with(|| {
                (
                    Person {
                        name: String::new(),
                        address: c.email.trim().to_owned(),
                    },
                    0,
                )
            });
            if !c.name.trim().is_empty() && (entry.0.name.is_empty() || used > entry.1) {
                entry.0.name = c.name.trim().to_owned();
                entry.1 = used;
            }
        }
        let mut people: Vec<Person> = by_address.into_values().map(|(p, _)| p).collect();
        people.sort_by_key(|p| {
            let shown = if p.name.is_empty() {
                &p.address
            } else {
                &p.name
            };
            (shown.to_lowercase(), p.address.to_lowercase())
        });
        Ok(people)
}

/// An account as the list names it: Google and Microsoft by their sign-in, the servers of an
/// IMAP account, the IMAP servers of a JMAP provider (the other app reads IMAP).
fn listed(account: &Account) -> Listed {
    let kind = match &account.mail.backend {
        MailBackend::Local => ListedKind::Local,
        MailBackend::GmailRest => ListedKind::Google,
        MailBackend::Graph => ListedKind::Microsoft,
        _ if account.profile == ProfileId::Google => ListedKind::Google,
        _ if account.profile == ProfileId::Microsoft => ListedKind::Microsoft,
        MailBackend::Imap(imap) => ListedKind::Imap {
            imap: imap.clone(),
            smtp: match &account.submit.backend {
                SubmitBackend::Smtp(smtp) => Some(smtp.endpoint.clone()),
                _ => None,
            },
        },
        MailBackend::Jmap { .. } => {
            let profile = hyperbox_providers::by_id(account.profile);
            let endpoint =
                |s: hyperbox_providers::Server| hyperbox_core::contract::model::Endpoint {
                    host: s.host.to_owned(),
                    port: s.port,
                    security: s.security,
                    user: account.address.clone(),
                };
            match profile.mail {
                Some(mail) => ListedKind::Imap {
                    imap: endpoint(mail),
                    smtp: profile.submit.map(endpoint),
                },
                None => ListedKind::Local,
            }
        }
    };
    Listed {
        name: account.name.clone(),
        address: account.address.clone(),
        kind,
    }
}

/// A new folder of an export: written as `<name> (not complete)` (or `… 2`, `… 3` when that is
/// taken), and named `<name>` (or `<name> 2`, `<name> 3`) only when all of it is written. A
/// folder that is never finished keeps its "not complete" name; Hyperbox removes nothing.
pub(crate) struct NewFolder {
    into: PathBuf,
    base: String,
    /// Where the export writes now.
    pub temp: PathBuf,
}

impl NewFolder {
    pub(crate) fn begin(into: &Path, name: &str) -> Result<NewFolder, String> {
        let base = safe_name(name);
        let temp_base = format!("{base} (not complete)");
        for n in 1..1000 {
            let temp = into.join(numbered(&temp_base, n));
            match std::fs::create_dir(&temp) {
                Ok(()) => {
                    return Ok(NewFolder {
                        into: into.to_path_buf(),
                        base,
                        temp,
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(failed(into, &e)),
            }
        }
        Err(TOO_MANY.into())
    }

    /// Gives the complete folder its name, the first one that is free.
    pub(crate) fn finish(self) -> Result<PathBuf, String> {
        for n in 1..1000 {
            let path = self.into.join(numbered(&self.base, n));
            match rename_new(&self.temp, &path) {
                Ok(()) => return Ok(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(failed(&self.into, &e)),
            }
        }
        Err(TOO_MANY.into())
    }
}

const TOO_MANY: &str = "This folder has too many exports. Pick another folder.";

/// A new file `<stem>.<extension>` in `dir` holding `bytes`, or `<stem> 2.<extension>`… when
/// the name is taken.
fn new_file(dir: &Path, stem: &str, extension: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let base = safe_name(stem);
    for n in 1..1000 {
        let path = dir.join(format!("{}.{extension}", numbered(&base, n)));
        match write_new(&path, bytes) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(failed(dir, &e)),
        }
    }
    Err(TOO_MANY.into())
}

fn numbered(base: &str, n: usize) -> String {
    if n == 1 {
        base.to_owned()
    } else {
        format!("{base} {n}")
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_new(path, bytes).map_err(|e| failed(path, &e))
}

/// A write error for people: where, and why.
fn failed(path: &Path, error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => format!(
            "Hyperbox cannot write in {}. Pick another folder.",
            path.display()
        ),
        std::io::ErrorKind::StorageFull => {
            "The disk is full. Make space, or pick another folder.".to_owned()
        }
        _ => {
            log::warn!("an export did not write in {}: {error}", path.display());
            format!(
                "Hyperbox could not write in {}. Check the disk, then try again.",
                path.display()
            )
        }
    }
}

/// A read error of an export for people; the error goes to the log.
fn not_read(what: &str, error: impl std::fmt::Display) -> String {
    log::warn!("an export did not read {what}: {error}");
    format!("Hyperbox could not read {what}. Try the export again.")
}
