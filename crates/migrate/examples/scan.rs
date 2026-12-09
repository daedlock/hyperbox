//! Prints what a scan finds under a home folder, one account a line: a way to compare the scan
//! with what the other app shows (docs/adr/0027).
//!
//!     cargo run -p hyperbox-migrate --example scan -- <home> [linux|macos]

use std::path::Path;

use hyperbox_migrate::{AccountKind, Platform, Roots, Server, scan};

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(home) = args.next() else {
        eprintln!("usage: scan <home> [linux|macos]");
        std::process::exit(2);
    };
    let platform = match args.next().as_deref() {
        Some("macos") => Platform::MacOs,
        _ => Platform::Linux,
    };
    for app in scan(&Roots::under(Path::new(&home), platform)) {
        println!(
            "{} {:?} profile={:?} {}",
            app.app.name,
            app.install,
            app.profile_name,
            app.profile.display()
        );
        for problem in &app.problems {
            println!("  problem: {problem:?}");
        }
        for a in &app.accounts {
            let kind = match &a.kind {
                AccountKind::Imap { imap, smtp } => format!(
                    "imap {} smtp {}",
                    server(imap),
                    smtp.as_ref().map_or("none".into(), server)
                ),
                other => format!("{other:?}").to_lowercase(),
            };
            println!(
                "  {} name={:?} label={:?} sign_in={:?} check={:?} other={:?} {kind}",
                a.address,
                a.display_name,
                a.label,
                a.sign_in,
                a.check(),
                a.other_addresses
            );
        }
    }
}

fn server(s: &Server) -> String {
    format!("{}:{} {:?} user={:?}", s.host, s.port, s.security, s.user)
}
