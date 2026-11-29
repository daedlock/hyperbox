//! Prints what this desktop gives Hyperbox, and how long each step takes:
//! `cargo run -p hyperbox-desktop --example probe`.

use std::time::Instant;

fn main() {
    let start = Instant::now();
    let appearance = hyperbox_desktop::read();
    let read = start.elapsed();
    let tokens = hyperbox_tokens::bundled();
    let json = hyperbox_tokens::system::palettes_json(&tokens, &appearance.desktop_colors());
    println!("{appearance:#?}");
    println!("{:?}", appearance.desktop_colors());
    println!(
        "read {read:?}, palettes {:?} ({} bytes)",
        start.elapsed() - read,
        json.map_or(0, |j| j.len())
    );
}
