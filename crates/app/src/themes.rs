//! `Themes`: a QML singleton for the theme engine (docs/adr/0019): the stock and custom themes with
//! both palettes made, drafts for the editor, Fix, save and delete, imports and exports. Every call
//! runs on a worker thread (the engine and the theme files) and answers with `answered`.
//! The Hyperbox theme is `Theme.qml`'s own; the Desktop theme comes from `DesktopTheme`.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        // `[{ id, kind: "stock" | "custom", name, origin, theme, dark, light }]`, stock first; each
        // version is `{ palette, colors, fails }`. Empty until the first read is done.
        #[qproperty(QString, list_json, READ, NOTIFY, cxx_name = "listJson")]
        type Themes = super::ThemesRust;

        /// Runs `op` with JSON `args` on a worker; `answered(request, json)` gives the result,
        /// `{ "error": "…" }` when it failed. Ops: `draft` { theme }, `fix` { theme },
        /// `save` { id?, theme }, `remove` { id }, `import` { text?, file?, name }, `export` { id, file }.
        #[qinvokable]
        fn call(self: Pin<&mut Themes>, request: i32, op: &QString, args: &QString);
        /// Reads the themes again (an agent changed a theme file).
        #[qinvokable]
        fn reload(self: Pin<&mut Themes>);

        #[qsignal]
        fn answered(self: Pin<&mut Themes>, request: i32, json: QString);
    }

    impl cxx_qt::Initialize for Themes {}
    impl cxx_qt::Threading for Themes {}
}

use std::path::{Path, PathBuf};
use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hyperbox_tokens::import::import;
use hyperbox_tokens::stock;
use hyperbox_tokens::system::Scheme;
use hyperbox_tokens::theme::{self, Theme};
use hyperbox_tokens::{Error, Tokens};
use serde_json::{Value, json};

#[derive(Default)]
pub struct ThemesRust {
    list_json: QString,
}

/// Where the person's themes live: `themes/` in the profile's home folder.
fn dir() -> PathBuf {
    hyperbox_core::profile::home().join("themes")
}

fn names(tokens: &Tokens) -> Vec<String> {
    tokens.color.tokens.iter().map(|t| t.name.clone()).collect()
}

fn entry(tokens: &Tokens, id: &str, kind: &str, origin: &str, t: &Theme) -> Result<Value, Error> {
    let made = theme::theme_json(tokens, t)?;
    Ok(json!({
        "id": id, "kind": kind, "name": t.name, "origin": origin, "theme": t.to_json(),
        "dark": made["dark"], "light": made["light"],
    }))
}

/// The stock themes, then the person's themes by name.
fn list(tokens: &Tokens) -> Value {
    let known = names(tokens);
    let known: Vec<&str> = known.iter().map(String::as_str).collect();
    // The stock themes never change: made once per run.
    static STOCK: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
    let mut out = STOCK
        .get_or_init(|| {
            stock::ALL
                .iter()
                .filter_map(|s| {
                    s.theme()
                        .and_then(|t| {
                            entry(tokens, &format!("stock:{}", s.id), "stock", s.flavors, &t)
                        })
                        .inspect_err(|e| log::warn!("stock theme {}: {e}", s.id))
                        .ok()
                })
                .collect()
        })
        .clone();
    let mut custom: Vec<(String, Theme)> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e == "hyperbox-theme"))
        .filter_map(|f| {
            let text = std::fs::read_to_string(f.path()).ok()?;
            let id = f.path().file_stem()?.to_string_lossy().into_owned();
            match theme::read(&text, &known) {
                Ok((t, _)) => Some((id, t)),
                Err(e) => {
                    log::warn!("theme file {}: {e}", f.path().display());
                    None
                }
            }
        })
        .collect();
    custom.sort_by_key(|(_, t)| t.name.to_lowercase());
    for (id, t) in custom {
        let origin = t
            .author
            .as_deref()
            .map(|a| format!("By {a}"))
            .unwrap_or_else(|| "Made by you".into());
        match entry(tokens, &format!("custom:{id}"), "custom", &origin, &t) {
            Ok(e) => out.push(e),
            Err(e) => log::warn!("theme {id}: {e}"),
        }
    }
    Value::Array(out)
}

/// A file name for a new theme: its name in lowercase letters and digits, and a short suffix so two
/// themes with one name do not share a file.
fn new_id(name: &str) -> String {
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() ^ d.as_secs() as u32)
        .unwrap_or_default();
    format!(
        "{}-{:06x}",
        if slug.is_empty() { "theme" } else { &slug },
        nonce & 0xff_ffff
    )
}

/// A custom id that names a file inside `dir()` and nothing else.
fn custom_path(id: &str) -> Result<PathBuf, Error> {
    let id = id.strip_prefix("custom:").unwrap_or(id);
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(Error::new("not a theme id"));
    }
    Ok(dir().join(format!("{id}.hyperbox-theme")))
}

/// The themes as agents see them, without palettes: Hyperbox's own, Desktop, the stock themes
/// and the person's themes with their seeds.
pub(crate) fn summaries() -> Vec<Value> {
    let tokens = hyperbox_tokens::bundled();
    let known = names(&tokens);
    let known: Vec<&str> = known.iter().map(String::as_str).collect();
    let mut out = vec![
        json!({"id": "hyperbox", "kind": "builtin", "name": "Hyperbox"}),
        json!({"id": "desktop", "kind": "desktop", "name": "Desktop",
               "about": "Made from the desktop's accent color"}),
    ];
    out.extend(stock::ALL.iter().filter_map(|s| {
        let t = s.theme().ok()?;
        Some(json!({"id": format!("stock:{}", s.id), "kind": "stock", "name": t.name}))
    }));
    let mut custom: Vec<Value> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e == "hyperbox-theme"))
        .filter_map(|f| {
            let text = std::fs::read_to_string(f.path()).ok()?;
            let id = f.path().file_stem()?.to_string_lossy().into_owned();
            let (t, _) = theme::read(&text, &known).ok()?;
            let file: Value = serde_json::from_str(&t.to_json()).ok()?;
            Some(
                json!({"id": format!("custom:{id}"), "kind": "custom", "name": t.name,
                        "dark": file["dark"], "light": file["light"]}),
            )
        })
        .collect();
    custom.sort_by_key(|t| t["name"].as_str().unwrap_or_default().to_lowercase());
    out.extend(custom);
    out
}

/// The file text of the person's theme `id` (`custom:…`).
pub(crate) fn custom_text(id: &str) -> Result<String, Error> {
    std::fs::read_to_string(custom_path(id)?).map_err(|_| Error::new("The theme is gone."))
}

/// Writes the person's theme: to `id`'s file, or a new file. Returns its id (`custom:…`).
pub(crate) fn save_custom(id: Option<&str>, t: &Theme) -> Result<String, Error> {
    let id = match id {
        Some(id) => id.strip_prefix("custom:").unwrap_or(id).to_string(),
        None => new_id(&t.name),
    };
    let path = custom_path(&id)?;
    std::fs::create_dir_all(dir()).map_err(|e| Error::new(e.to_string()))?;
    std::fs::write(&path, t.to_json()).map_err(|e| Error::new(e.to_string()))?;
    Ok(format!("custom:{id}"))
}

pub(crate) fn remove_custom(id: &str) -> Result<(), Error> {
    std::fs::remove_file(custom_path(id)?).map_err(|e| Error::new(e.to_string()))
}

/// A theme file's text as a theme (unknown color names are left out).
pub(crate) fn read_text(text: &str) -> Result<Theme, Error> {
    let tokens = hyperbox_tokens::bundled();
    let known = names(&tokens);
    let known: Vec<&str> = known.iter().map(String::as_str).collect();
    theme::read(text, &known).map(|(t, _)| t)
}

/// The color token names a theme may set.
pub(crate) fn color_names() -> Vec<String> {
    names(&hyperbox_tokens::bundled())
}

/// The contrast rules each version of `t` breaks, as "dark: …" lines; empty when it passes.
pub(crate) fn audit_fails(t: &Theme) -> Result<Vec<String>, Error> {
    let tokens = hyperbox_tokens::bundled();
    let mut out = Vec::new();
    for scheme in Scheme::ALL {
        let made = theme::make(&tokens, scheme, &t.seed(scheme))?;
        out.extend(
            made.fails
                .into_iter()
                .map(|f| format!("{}: {f}", theme::scheme_key(scheme))),
        );
    }
    Ok(out)
}

fn parse_theme(tokens: &Tokens, args: &Value) -> Result<Theme, Error> {
    let known = names(tokens);
    let known: Vec<&str> = known.iter().map(String::as_str).collect();
    theme::read(args["theme"].as_str().unwrap_or_default(), &known).map(|(t, _)| t)
}

fn local_path(file: &str) -> Result<PathBuf, Error> {
    let path = file.strip_prefix("file://").unwrap_or(file);
    let path = percent_decode(path);
    Path::new(&path)
        .is_absolute()
        .then(|| PathBuf::from(path))
        .ok_or_else(|| Error::new("not a local file"))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn run(op: &str, args: &Value) -> Result<Value, Error> {
    let tokens = hyperbox_tokens::bundled();
    match op {
        "draft" => theme::theme_json(&tokens, &parse_theme(&tokens, args)?),
        "fix" => {
            let mut t = parse_theme(&tokens, args)?;
            for scheme in Scheme::ALL {
                let seed = match scheme {
                    Scheme::Dark => &mut t.dark,
                    Scheme::Light => &mut t.light,
                };
                if let Some(s) = seed {
                    *s = theme::fix(&tokens, scheme, s)?;
                }
            }
            Ok(json!({ "theme": t.to_json() }))
        }
        "save" => {
            let t = parse_theme(&tokens, args)?;
            let id = match args["id"].as_str().filter(|s| !s.is_empty()) {
                Some(id) => id.strip_prefix("custom:").unwrap_or(id).to_string(),
                None => new_id(&t.name),
            };
            let path = custom_path(&id)?;
            std::fs::create_dir_all(dir()).map_err(|e| Error::new(e.to_string()))?;
            std::fs::write(&path, t.to_json()).map_err(|e| Error::new(e.to_string()))?;
            Ok(json!({ "id": format!("custom:{id}") }))
        }
        "remove" => {
            let path = custom_path(args["id"].as_str().unwrap_or_default())?;
            std::fs::remove_file(path).map_err(|e| Error::new(e.to_string()))?;
            Ok(json!({ "ok": true }))
        }
        "import" => {
            let (text, name) = match args["file"].as_str() {
                Some(file) => {
                    let path = local_path(file)?;
                    let meta = std::fs::metadata(&path).map_err(|e| Error::new(e.to_string()))?;
                    if meta.len() as usize > theme::MAX_FILE_BYTES {
                        return Err(Error::new("The file is larger than 64 KB."));
                    }
                    let text = std::fs::read_to_string(&path)
                        .map_err(|_| Error::new("It is not a theme."))?;
                    let name = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let size = meta.len();
                    (
                        text,
                        json!({ "file": path.file_name().map(|n| n.to_string_lossy().into_owned()), "size": size, "stem": name }),
                    )
                }
                None => (
                    args["text"].as_str().unwrap_or_default().to_string(),
                    json!({ "stem": "Pasted theme" }),
                ),
            };
            let known = names(&tokens);
            let known: Vec<&str> = known.iter().map(String::as_str).collect();
            let imported = import(&text, name["stem"].as_str().unwrap_or("Theme"), &known)?;
            let made = theme::theme_json(&tokens, &imported.theme)?;
            Ok(json!({
                "kind": imported.kind.label(), "name": imported.theme.name, "theme": imported.theme.to_json(),
                "sourceColors": imported.source_colors, "unknownTokens": imported.notes.unknown_tokens,
                "newerVersion": imported.notes.newer_version, "file": name["file"], "size": name["size"],
                "darkOnly": imported.theme.light.is_none(), "lightOnly": imported.theme.dark.is_none(),
                "dark": made["dark"], "light": made["light"],
            }))
        }
        "export" => {
            let id = args["id"].as_str().unwrap_or_default();
            let text = match id.strip_prefix("stock:") {
                Some(s) => stock::ALL
                    .iter()
                    .find(|x| x.id == s)
                    .ok_or_else(|| Error::new("no such theme"))?
                    .theme()?
                    .to_json(),
                None => std::fs::read_to_string(custom_path(id)?)
                    .map_err(|e| Error::new(e.to_string()))?,
            };
            match args["file"].as_str() {
                Some(file) => {
                    std::fs::write(local_path(file)?, &text)
                        .map_err(|e| Error::new(e.to_string()))?;
                    Ok(json!({ "ok": true }))
                }
                None => Ok(json!({ "text": text })),
            }
        }
        "list" => Ok(list(&tokens)),
        _ => Err(Error::new(format!("unknown op {op}"))),
    }
}

impl cxx_qt::Initialize for qobject::Themes {
    fn initialize(self: Pin<&mut Self>) {
        self.reload();
    }
}

impl qobject::Themes {
    fn reload(self: Pin<&mut Self>) {
        let qt = self.qt_thread();
        std::thread::spawn(move || {
            let list = list(&hyperbox_tokens::bundled()).to_string();
            let _ = qt.queue(move |mut themes| {
                themes.as_mut().rust_mut().list_json = QString::from(list.as_str());
                themes.list_json_changed();
            });
        });
    }

    fn call(self: Pin<&mut Self>, request: i32, op: &QString, args: &QString) {
        let qt = self.qt_thread();
        let (op, args) = (op.to_string(), args.to_string());
        std::thread::spawn(move || {
            let args: Value = serde_json::from_str(&args).unwrap_or(Value::Null);
            let answer = run(&op, &args).unwrap_or_else(|e| json!({ "error": e.to_string() }));
            // A save or a delete changes the list.
            let changed = matches!(op.as_str(), "save" | "remove") && answer.get("error").is_none();
            let list = changed.then(|| list(&hyperbox_tokens::bundled()).to_string());
            let answer = answer.to_string();
            let _ = qt.queue(move |mut themes| {
                if let Some(list) = list {
                    themes.as_mut().rust_mut().list_json = QString::from(list.as_str());
                    themes.as_mut().list_json_changed();
                }
                themes.answered(request, QString::from(answer.as_str()));
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_name_only_files_in_the_themes_folder() {
        assert!(custom_path("moss-1a2b3c").is_ok());
        assert!(custom_path("custom:moss-1a2b3c").is_ok());
        for bad in ["", "../x", "a/b", "x.y", "custom:", "a b"] {
            assert!(custom_path(bad).is_err(), "{bad}");
        }
        let id = new_id("Rosé Pine / Dawn!");
        assert!(id.starts_with("ros-pine-dawn-"), "{id}");
        assert!(custom_path(&id).is_ok());
        assert!(new_id("!!!").starts_with("theme-"));
    }

    #[test]
    fn file_urls_decode() {
        assert_eq!(
            local_path("file:///tmp/My%20Theme.json").unwrap(),
            PathBuf::from("/tmp/My Theme.json")
        );
        assert!(local_path("relative/x").is_err());
    }
}
