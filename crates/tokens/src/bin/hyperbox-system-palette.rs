//! Dev tool: prints crates/tokens/data/tokens.json with its System themes made from a desktop's colors,
//! so the colors the app would show can be checked.
//! Usage: hyperbox-system-palette <accent #rrggbb | none> [<neutral surface #rrggbb>]

use std::process::ExitCode;

use hyperbox_tokens::color::{Oklch, parse_hex};
use hyperbox_tokens::system::{DesktopColors, Scheme, system_theme};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let color = |arg: Option<&String>| -> Result<Option<Oklch>, String> {
        match arg.map(String::as_str) {
            None | Some("none") => Ok(None),
            Some(hex) => parse_hex(hex)
                .map(|rgb| Some(Oklch::from_srgb(rgb)))
                .ok_or_else(|| format!("not a #rrggbb color: {hex}")),
        }
    };
    let desktop = match (args.len(), color(args.first()), color(args.get(1))) {
        (1..=2, Ok(accent), Ok(neutral)) => DesktopColors {
            accent,
            neutral: neutral.map(|n| (n.h, n.c)),
        },
        (_, Err(e), _) | (_, _, Err(e)) => return fail(&e),
        _ => {
            return fail(
                "usage: hyperbox-system-palette <accent #rrggbb | none> [<neutral #rrggbb>]",
            );
        }
    };
    match run(&desktop) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

fn run(desktop: &DesktopColors) -> Result<String, String> {
    let path = hyperbox_tokens::default_tokens_path();
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut raw: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let tokens = hyperbox_tokens::load(&path).map_err(|e| e.to_string())?;
    for scheme in Scheme::ALL {
        let theme = system_theme(&tokens, scheme, desktop).map_err(|e| e.to_string())?;
        for (family, values) in [("color", &theme.colors), ("shadow", &theme.shadows)] {
            let list = raw[family]["tokens"]
                .as_array_mut()
                .ok_or("tokens.json shape")?;
            for token in list {
                let name = token["name"].as_str().unwrap_or_default().to_string();
                if let Some(value) = values.get(&name) {
                    token["value"][scheme.theme_id()] = value.clone().into();
                }
            }
        }
    }
    serde_json::to_string_pretty(&raw).map_err(|e| e.to_string())
}

fn fail(message: &str) -> ExitCode {
    eprintln!("hyperbox-system-palette: {message}");
    ExitCode::FAILURE
}
