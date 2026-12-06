//! Dev tool: the page the reader would show for an HTML file, for the fidelity harness.
//! Usage: mail_document [--themed] <look> <out dir> <in.html>... (each `in` writes `<out dir>/<name>`)
//! `look` is the reader's CSS custom properties, e.g. `--hb-scheme:light;--hb-surface:#fff;...`.
//! `--themed`: the reader's "Match theme" is on, so a designed mail's colors map to the theme.
fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let themed = args.first().is_some_and(|a| a == "--themed");
    if themed {
        args.remove(0);
    }
    let [look, out_dir, files @ ..] = args.as_slice() else {
        eprintln!("usage: mail_document [--themed] <look> <out dir> <in.html>...");
        std::process::exit(64);
    };
    for file in files {
        let html = std::fs::read_to_string(file).expect("read the mail");
        let name = std::path::Path::new(file).file_name().expect("a file name");
        let document = hyperbox::html::document(&html, true, look, themed);
        std::fs::write(std::path::Path::new(out_dir).join(name), document).expect("write the page");
    }
}
