//! Sets up, updates and removes a mailbox in a real Cloudflare account, to test the engine without
//! the app.
//!
//! ```sh
//! export CLOUDFLARE_API_TOKEN=... CLOUDFLARE_TEST_DOMAIN=example.com
//! cargo run -p hyperbox-cloudflare --example setup -- me                          # the plan only
//! cargo run -p hyperbox-cloudflare --example setup -- me --yes ~/mailbox.json        # sets it up
//! cargo run -p hyperbox-cloudflare --example setup -- me --new-password ~/mailbox.json
//! cargo run -p hyperbox-cloudflare --example setup -- me --update ~/mailbox.json
//! cargo run -p hyperbox-cloudflare --example setup -- me --delete [~/mailbox.json]
//! ```
//!
//! The first form only reads. The next two write the sign-in to a new file that only you can read,
//! and never print the password. The last two read it from that file. They show their plan first, and
//! go on only when you type the address of the mailbox. `--delete` deletes the mailbox and all its
//! mail for good; the file only says how much mail there is.

use std::env;
use std::fmt::Debug;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::process::ExitCode;
use std::sync::Mutex;
use std::time::Instant;

use hyperbox_cloudflare::{
    Cloudflare, Mailbox, Plan, Planned, PlannedRemoval, PlannedUpdate, Record, Removal, Step,
    Stopped, Token, token_page,
};

type Failed = Box<dyn std::error::Error>;

#[derive(PartialEq)]
enum Wish {
    Look,
    SetUp,
    NewPassword,
    Update,
    Delete,
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Stopped: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Failed> {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (name, wish, path) = match args[..] {
        [name] if !name.starts_with('-') => (name, Wish::Look, None),
        [name, "--yes", path] => (name, Wish::SetUp, Some(path)),
        [name, "--new-password", path] => (name, Wish::NewPassword, Some(path)),
        [name, "--update", path] => (name, Wish::Update, Some(path)),
        [name, "--delete"] => (name, Wish::Delete, None),
        [name, "--delete", path] => (name, Wish::Delete, Some(path)),
        _ => {
            return Err(
                "usage: setup <name> [--yes <file> | --new-password <file> | \
                        --update <file> | --delete [<file>]]"
                    .into(),
            );
        }
    };
    let var = |key: &str| env::var(key).map_err(|_| format!("{key} is not set"));
    let address = format!("{name}@{}", var("CLOUDFLARE_TEST_DOMAIN")?);
    let cloudflare = Cloudflare::new(Token::new(&var("CLOUDFLARE_API_TOKEN")?)?)?;

    let start = Instant::now();
    let signed_in = cloudflare.sign_in().await?;
    println!(
        "Signed in ({:.1} s): {} domains, missing permissions: {:?}",
        start.elapsed().as_secs_f32(),
        signed_in.domains.len(),
        signed_in.missing
    );
    if !signed_in.missing.is_empty() {
        println!("Make a token: {}", token_page());
    }
    match wish {
        Wish::Update => return update(&cloudflare, &address, path).await,
        Wish::Delete => return delete(&cloudflare, &address, path).await,
        _ => {}
    }
    let start = Instant::now();
    let planned = cloudflare.plan(&address).await?;
    println!("Planned ({:.1} s)", start.elapsed().as_secs_f32());

    match (planned, wish) {
        (Planned::SetUp(plan), Wish::SetUp) => {
            print_plan(&plan);
            if !plan.blockers.is_empty() {
                return Err("the plan has a blocker".into());
            }
            let file = new_file(path)?;
            match set_up(&cloudflare, &plan).await {
                Ok(mailbox) => save(file, &mailbox),
                Err(err) => {
                    // Empty, and in the way of the next try.
                    std::fs::remove_file(path.unwrap_or_default())?;
                    Err(err)
                }
            }
        }
        (Planned::SetUp(plan), Wish::Look) => {
            print_plan(&plan);
            println!("Nothing was changed. Add --yes <file> to set it up.");
            Ok(())
        }
        (Planned::SetUp(_), _) => Err("there is no complete mailbox".into()),
        (Planned::Complete(found), Wish::NewPassword) => {
            let file = new_file(path)?;
            let start = Instant::now();
            let made = cloudflare.new_password(&found).await;
            println!("New password ({:.1} s)", start.elapsed().as_secs_f32());
            match made {
                Ok(mailbox) => save(file, &mailbox),
                Err(reason) => {
                    std::fs::remove_file(path.unwrap_or_default())?;
                    Err(format!("{reason:?}").into())
                }
            }
        }
        (Planned::Complete(found), _) => {
            println!("The mailbox is complete: {}", found.session);
            Ok(())
        }
    }
}

fn print_plan(plan: &Plan) {
    println!("{} (goes on from before: {})", plan.address, plan.resumes);
    for part in &plan.parts {
        let state = if part.exists { "there" } else { "new  " };
        println!("  {state}  {:?}", part.what);
    }
    print_records('+', &plan.records);
    for warning in &plan.warnings {
        println!("  warning  {warning:?}");
    }
    for blocker in &plan.blockers {
        println!("  BLOCKER  {blocker:?}  {}", blocker.page());
    }
}

fn print_records(sign: char, records: &[Record]) {
    for record in records {
        println!(
            "  DNS {sign}  {} {} {} {}",
            record.kind,
            record.name,
            record.priority.map(|p| p.to_string()).unwrap_or_default(),
            record.content.chars().take(70).collect::<String>()
        );
    }
}

/// Prints each step with its time.
struct Steps<S>(Mutex<(Instant, Option<(S, Instant)>)>);

impl<S: Debug> Steps<S> {
    fn new() -> Self {
        Self(Mutex::new((Instant::now(), None)))
    }

    fn next(&self, step: Option<S>) {
        let running = &mut self.0.lock().unwrap().1;
        if let Some((step, since)) = running.take() {
            println!("  {step:?}: {:.1} s", since.elapsed().as_secs_f32());
        }
        *running = step.map(|step| (step, Instant::now()));
    }

    fn end<T>(&self, done: Result<T, Stopped<S>>) -> Result<T, Failed> {
        self.next(None);
        let start = self.0.lock().unwrap().0;
        println!("All: {:.1} s", start.elapsed().as_secs_f32());
        done.map_err(|stopped| format!("at {:?}: {:?}", stopped.step, stopped.reason).into())
    }
}

async fn set_up(cloudflare: &Cloudflare, plan: &Plan) -> Result<Mailbox, Failed> {
    let steps = Steps::new();
    let hear = |step: Step| steps.next(Some(step));
    steps.end(cloudflare.set_up(plan, &hear).await)
}

async fn update(cloudflare: &Cloudflare, address: &str, path: Option<&str>) -> Result<(), Failed> {
    let mailbox = sign_in(path.ok_or("no file with the sign-in")?)?;
    let planned = cloudflare.plan_update(&mailbox).await;
    let plan = match planned.map_err(|reason| format!("{reason:?}"))? {
        PlannedUpdate::Update(plan) => plan,
        other => {
            println!("There is no update: {other:?}");
            return Ok(());
        }
    };
    println!("{} in the account {}", plan.address, plan.account);
    println!("  version {:?} becomes {}", plan.now, plan.then);
    println!("  Nothing else changes.");
    if !agrees(address)? {
        return Ok(());
    }
    let steps = Steps::new();
    let hear = |step| steps.next(Some(step));
    let done = steps.end(cloudflare.update(&plan, &mailbox.password, &hear).await)?;
    println!("{done:?}");
    Ok(())
}

async fn delete(cloudflare: &Cloudflare, address: &str, path: Option<&str>) -> Result<(), Failed> {
    let mailbox = path.map(sign_in).transpose()?;
    let planned = cloudflare.plan_removal(address, mailbox.as_ref()).await;
    let plan = match planned.map_err(|reason| format!("{reason:?}"))? {
        PlannedRemoval::Removal(plan) => plan,
        other => {
            println!("There is nothing to delete: {other:?}");
            return Ok(());
        }
    };
    print_removal(&plan);
    if !plan.blockers.is_empty() {
        return Err("the plan has a blocker".into());
    }
    if !agrees(address)? {
        return Ok(());
    }
    let dmarc_too = plan.dmarc_choice.is_some()
        && typed("Type yes to delete the DMARC record too, or nothing to keep it")? == "yes";
    let steps = Steps::new();
    let hear = |step, left: Option<u64>| match left {
        Some(left) => println!("  {left} messages are left"),
        None => steps.next(Some(step)),
    };
    steps.end(cloudflare.remove(&plan, dmarc_too, &hear).await)?;
    println!("The mailbox is gone.");
    Ok(())
}

fn print_removal(plan: &Removal) {
    println!(
        "{} in the account {} (goes on from before: {})",
        plan.address, plan.account, plan.resumes
    );
    for part in &plan.goes {
        println!("  goes   {part:?}");
    }
    print_records('-', &plan.records);
    if let Some(record) = &plan.dmarc_choice {
        println!("  asks   {} {}", record.name, record.content);
    }
    for part in &plan.stays {
        println!("  stays  {:?}: {:?}", part.part, part.why);
    }
    println!("  later mail: {:?}", plan.later_mail);
    for blocker in &plan.blockers {
        println!("  BLOCKER  {blocker:?}  {}", blocker.page());
    }
}

/// The person types the whole address, so that no key pressed by mistake is a yes.
fn agrees(address: &str) -> Result<bool, Failed> {
    let agrees = typed("Type the address of the mailbox to go on")? == address.to_lowercase();
    if !agrees {
        println!("Nothing was changed.");
    }
    Ok(agrees)
}

fn typed(question: &str) -> Result<String, Failed> {
    print!("{question}: ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_owned())
}

/// From the file that a set-up wrote.
fn sign_in(path: &str) -> Result<Mailbox, Failed> {
    let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    let text = |name: &str| {
        let text = json[name].as_str().map(str::to_owned);
        text.ok_or_else(|| format!("the file has no {name}"))
    };
    Ok(Mailbox {
        address: text("address")?,
        session: text("session")?,
        password: text("password")?,
        version: None,
    })
}

/// Made before the set-up: a password that cannot be written would be lost.
fn new_file(path: Option<&str>) -> Result<File, Failed> {
    let path = path.ok_or("no file for the result")?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(path)
        .map_err(|err| format!("cannot make {path}: {err}").into())
}

fn save(mut file: File, mailbox: &Mailbox) -> Result<(), Failed> {
    let json = serde_json::json!({
        "address": mailbox.address,
        "session": mailbox.session,
        "password": mailbox.password,
    });
    writeln!(file, "{json}")?;
    println!("The mailbox works. Its sign-in is in the file.");
    Ok(())
}
