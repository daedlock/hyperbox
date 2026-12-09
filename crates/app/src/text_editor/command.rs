//! What the editor command in Settings › Advanced › Text editor runs. A command is read as a
//! shell would split it (`emacsclient -c`, `"/opt/My Editor/bin/ed"`), as git reads its editor
//! setting, and the file goes at the end. An empty command is `$VISUAL`, then `$EDITOR`.
//!
//! Hyperbox has no terminal of its own, so an editor that runs in one (Vim, Nano, Helix) opens
//! in the person's terminal. Every editor runs inside a small `sh` wrapper that writes the
//! editor's exit status to a file: a terminal often hands its window to a server process and
//! ends at once, and the status file is then the only sign that the editor closed.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// The wrapper: `sh -c WRAPPER sh <status file> <editor…> <file>`. It runs the editor and writes
/// its exit status, so the end is known even when the terminal's own process ends first.
const WRAPPER: &str = r#"status=$1; shift; "$@"; echo $? > "$status""#;

/// Editors that run in a terminal, by program name.
const TERMINAL_EDITORS: &[&str] = &[
    "vi", "vim", "nvim", "nano", "pico", "micro", "hx", "helix", "kak", "joe", "jed", "ne", "mg",
    "amp", "ox", "kibi", "edit", "vis", "elvis", "nvi", "neatvi", "zile", "jove",
];

/// GUI editors that give the file to a running instance and end at once, unless a flag makes
/// them wait: (program, the flags that wait, the flag to suggest).
const WAIT_FLAGS: &[(&str, &[&str], &str)] = &[
    ("code", &["--wait", "-w"], "--wait"),
    ("code-insiders", &["--wait", "-w"], "--wait"),
    ("codium", &["--wait", "-w"], "--wait"),
    ("cursor", &["--wait", "-w"], "--wait"),
    ("windsurf", &["--wait", "-w"], "--wait"),
    ("subl", &["--wait", "-w"], "--wait"),
    ("zed", &["--wait", "-w"], "--wait"),
    ("zeditor", &["--wait", "-w"], "--wait"),
    ("gedit", &["--wait", "-w"], "--wait"),
    ("xed", &["--wait", "-w"], "--wait"),
    ("kate", &["--block", "-b"], "--block"),
    ("atom", &["--wait", "-w"], "--wait"),
    ("pulsar", &["--wait", "-w"], "--wait"),
    ("mate", &["--wait", "-w"], "--wait"),
    ("bbedit", &["--wait", "-w"], "--wait"),
    ("open", &["--wait-apps", "-W"], "-W"),
];

/// The names people know the common editors by.
const NAMES: &[(&str, &str)] = &[
    ("vi", "Vi"),
    ("vim", "Vim"),
    ("nvim", "Neovim"),
    ("hx", "Helix"),
    ("helix", "Helix"),
    ("kak", "Kakoune"),
    ("joe", "JOE"),
    ("emacs", "Emacs"),
    ("emacsclient", "Emacs"),
    ("code", "VS Code"),
    ("code-insiders", "VS Code"),
    ("codium", "VSCodium"),
    ("cursor", "Cursor"),
    ("windsurf", "Windsurf"),
    ("subl", "Sublime Text"),
    ("zed", "Zed"),
    ("zeditor", "Zed"),
    ("kate", "Kate"),
    ("kwrite", "KWrite"),
    ("gnome-text-editor", "Text Editor"),
    ("xed", "Xed"),
    ("mousepad", "Mousepad"),
    ("pluma", "Pluma"),
    ("featherpad", "FeatherPad"),
    ("atom", "Atom"),
    ("pulsar", "Pulsar"),
    ("mate", "TextMate"),
    ("bbedit", "BBEdit"),
    ("open", "TextEdit"),
];

/// Terminals in the order Hyperbox tries them when `$TERMINAL` names none, with the arguments
/// that come before the command they run.
const TERMINALS: &[(&str, &str, &[&str])] = &[
    ("xdg-terminal-exec", "your terminal", &[]),
    ("kitty", "Kitty", &[]),
    ("foot", "foot", &[]),
    ("alacritty", "Alacritty", &["-e"]),
    ("wezterm", "WezTerm", &["start", "--"]),
    ("ghostty", "Ghostty", &["-e"]),
    ("ptyxis", "Ptyxis", &["--"]),
    ("konsole", "Konsole", &["-e"]),
    ("gnome-terminal", "GNOME Terminal", &["--"]),
    ("kgx", "Console", &["--"]),
    ("xfce4-terminal", "Xfce Terminal", &["-x"]),
    ("terminator", "Terminator", &["-x"]),
    ("tilix", "Tilix", &["-e"]),
    ("xterm", "xterm", &["-e"]),
];

/// How this system opens a terminal for an editor (`Platform::editor_terminal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalKind {
    /// A terminal program that takes a command to run: `$TERMINAL`, `xdg-terminal-exec` or
    /// a known one on `PATH`.
    Emulator,
    /// macOS: Terminal.app, through AppleScript.
    TerminalApp,
}

/// What the program sees of the system: the folders of `PATH`, the editor and terminal
/// variables. Tests make their own.
#[derive(Debug, Clone)]
pub struct Env {
    pub path: Vec<PathBuf>,
    pub visual: Option<String>,
    pub editor: Option<String>,
    pub terminal: Option<String>,
    pub kind: TerminalKind,
}

impl Env {
    /// This process's environment. A desktop starts apps with a short `PATH`, so the folders
    /// where people install their own programs are searched too.
    pub fn current(kind: TerminalKind) -> Self {
        let var = |name| {
            std::env::var(name)
                .ok()
                .filter(|v: &String| !v.trim().is_empty())
        };
        let mut path: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        let home = std::env::home_dir();
        let extra = [
            home.as_ref().map(|h| h.join(".local/bin")),
            home.as_ref().map(|h| h.join(".cargo/bin")),
            home.as_ref().map(|h| h.join("bin")),
            Some("/usr/local/bin".into()),
            Some("/opt/homebrew/bin".into()),
            Some("/snap/bin".into()),
            Some("/usr/bin".into()),
            Some("/bin".into()),
        ];
        for dir in extra.into_iter().flatten() {
            if !path.contains(&dir) {
                path.push(dir);
            }
        }
        Self {
            path,
            visual: var("VISUAL"),
            editor: var("EDITOR"),
            terminal: var("TERMINAL"),
            kind,
        }
    }

    /// `program` as a file that can run: a path as it is, a bare name on `PATH`.
    fn find(&self, program: &str) -> Option<PathBuf> {
        if program.contains('/') {
            let path = PathBuf::from(program);
            return runnable(&path).then_some(path);
        }
        self.path
            .iter()
            .map(|dir| dir.join(program))
            .find(|p| runnable(p))
    }
}

fn runnable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// Why a command cannot be used. The settings and the composer say each in words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "problem", rename_all = "camelCase")]
pub enum Problem {
    /// The field is empty, and so are `$VISUAL` and `$EDITOR`.
    Empty,
    /// An open quote, or nothing but spaces.
    Unreadable,
    /// The program is not on this computer.
    NotFound { program: String },
    /// A GUI editor that ends at once unless it waits: `fix` is the command that waits.
    NoWait { fix: String },
    /// A terminal editor, and Hyperbox found no terminal to open it in.
    NoTerminal,
}

/// A command that can run: its name for people, the terminal it opens in, and from where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editor {
    /// The editor's program and arguments, before the file.
    pub argv: Vec<String>,
    /// "Neovim", "VS Code", or the program's own name.
    pub name: String,
    /// The terminal it runs in ("Kitty"), when it runs in one.
    pub terminal: Option<Terminal>,
    /// `$EDITOR` or `$VISUAL` when the field was empty.
    pub from_env: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminal {
    pub name: String,
    /// The terminal and its arguments before the command (empty for Terminal.app).
    pub argv: Vec<String>,
}

/// The answer to a check, for QML: `{ ok, name, terminal, fromEnv, envCommand, problem, program,
/// fix }`. `envCommand` is `$VISUAL` or `$EDITOR` when the field is empty (its placeholder).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    ok: bool,
    name: String,
    terminal: String,
    from_env: String,
    env_command: String,
    #[serde(flatten)]
    problem: Option<Problem>,
}

/// Checks `command` against `env`: the editor it runs, or why it cannot.
pub fn resolve(command: &str, env: &Env) -> Result<Editor, Problem> {
    let (command, from_env) = if command.trim().is_empty() {
        match (&env.visual, &env.editor) {
            (Some(v), _) => (v.as_str(), Some("$VISUAL")),
            (None, Some(e)) => (e.as_str(), Some("$EDITOR")),
            (None, None) => return Err(Problem::Empty),
        }
    } else {
        (command, None)
    };
    let argv = shlex::split(command)
        .filter(|a| !a.is_empty())
        .ok_or(Problem::Unreadable)?;
    let program = &argv[0];
    env.find(program).ok_or_else(|| Problem::NotFound {
        program: program.clone(),
    })?;
    let base = base_name(program);
    if let Some((_, flags, fix)) = WAIT_FLAGS.iter().find(|(p, _, _)| *p == base)
        && !argv[1..].iter().any(|a| flags.contains(&a.as_str()))
    {
        let mut fixed = argv.clone();
        fixed.insert(1, (*fix).to_string());
        return Err(Problem::NoWait {
            fix: shlex::try_join(fixed.iter().map(String::as_str)).unwrap_or_default(),
        });
    }
    let terminal = if in_terminal(&base, &argv[1..]) {
        Some(find_terminal(env).ok_or(Problem::NoTerminal)?)
    } else {
        None
    };
    Ok(Editor {
        name: name_of(&base),
        terminal,
        argv,
        from_env,
    })
}

/// `resolve` as QML reads it.
pub fn check(command: &str, env: &Env) -> Check {
    let env_command = if command.trim().is_empty() {
        env.visual
            .clone()
            .or(env.editor.clone())
            .unwrap_or_default()
    } else {
        String::new()
    };
    match resolve(command, env) {
        Ok(editor) => Check {
            ok: true,
            name: editor.name,
            terminal: editor.terminal.map(|t| t.name).unwrap_or_default(),
            from_env: editor.from_env.unwrap_or_default().into(),
            env_command,
            problem: None,
        },
        Err(problem) => Check {
            ok: false,
            // "VS Code closes at once…": the problems of a program that exists name it.
            name: match problem {
                Problem::NoWait { .. } | Problem::NoTerminal => editor_name(command, env),
                _ => String::new(),
            },
            terminal: String::new(),
            from_env: match (&env.visual, &env.editor) {
                _ if !command.trim().is_empty() => String::new(),
                (Some(_), _) => "$VISUAL".into(),
                (None, Some(_)) => "$EDITOR".into(),
                (None, None) => String::new(),
            },
            env_command,
            problem: Some(problem),
        },
    }
}

/// The name of the command's program ("VS Code"), whether or not it can run.
fn editor_name(command: &str, env: &Env) -> String {
    let command = if command.trim().is_empty() {
        env.visual
            .as_deref()
            .or(env.editor.as_deref())
            .unwrap_or("")
    } else {
        command
    };
    shlex::split(command)
        .and_then(|argv| argv.into_iter().next())
        .map(|program| name_of(&base_name(&program)))
        .unwrap_or_default()
}

/// The program and arguments that open `file` in `editor`, writing the exit status to
/// `status`.
pub fn launch(editor: &Editor, file: &Path, status: &Path) -> Vec<String> {
    let mut inner = vec![
        "/bin/sh".to_string(),
        "-c".into(),
        WRAPPER.into(),
        "sh".into(),
        status.display().to_string(),
    ];
    inner.extend(editor.argv.iter().cloned());
    inner.push(file.display().to_string());
    match &editor.terminal {
        None => inner,
        Some(t) if t.argv.is_empty() => {
            // Terminal.app runs a line of shell in a new window, and closes nothing by itself.
            let line = shlex::try_join(inner.iter().map(String::as_str)).unwrap_or_default();
            let script = format!(
                "tell application \"Terminal\"\nactivate\ndo script \"{}; exit\"\nend tell",
                line.replace('\\', "\\\\").replace('"', "\\\"")
            );
            vec!["/usr/bin/osascript".into(), "-e".into(), script]
        }
        Some(t) => t.argv.iter().cloned().chain(inner).collect(),
    }
}

fn base_name(program: &str) -> String {
    Path::new(program)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| program.to_string())
}

fn name_of(base: &str) -> String {
    NAMES
        .iter()
        .find(|(p, _)| *p == base)
        .map(|(_, n)| (*n).to_string())
        .unwrap_or_else(|| base.to_string())
}

/// Whether the editor needs a terminal: a known terminal editor, or Emacs told not to open a
/// window.
fn in_terminal(base: &str, args: &[String]) -> bool {
    match base {
        "emacs" => args.iter().any(|a| {
            matches!(
                a.as_str(),
                "-nw" | "--no-window-system" | "-t" | "--terminal"
            )
        }),
        "emacsclient" => args
            .iter()
            .any(|a| matches!(a.as_str(), "-t" | "-nw" | "--tty")),
        _ => TERMINAL_EDITORS.contains(&base),
    }
}

fn find_terminal(env: &Env) -> Option<Terminal> {
    if env.kind == TerminalKind::TerminalApp {
        return Some(Terminal {
            name: "Terminal".into(),
            argv: Vec::new(),
        });
    }
    // `$TERMINAL` takes `-e` and a command, as xdg-terminal-exec and i3-sensible-terminal read it.
    if let Some(chosen) = env.terminal.as_deref().and_then(shlex::split)
        && let Some(program) = chosen.first()
        && env.find(program).is_some()
    {
        let base = base_name(program);
        let known = TERMINALS.iter().find(|(p, _, _)| *p == base);
        let mut argv = chosen.clone();
        argv.extend(
            known
                .map(|(_, _, args)| args.iter().map(|a| (*a).to_string()).collect())
                .unwrap_or_else(|| vec!["-e".to_string()]),
        );
        return Some(Terminal {
            name: known.map(|(_, n, _)| (*n).to_string()).unwrap_or(base),
            argv,
        });
    }
    TERMINALS.iter().find_map(|(program, name, args)| {
        let path = env.find(program)?;
        let mut argv = vec![path.display().to_string()];
        argv.extend(args.iter().map(|a| (*a).to_string()));
        Some(Terminal {
            name: (*name).to_string(),
            argv,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A folder of fake programs (empty files with the run bit).
    fn bin(programs: &[&str]) -> (tempdir::Dir, Env) {
        let dir = tempdir::Dir::new();
        for p in programs {
            let path = dir.path().join(p);
            fs::write(&path, "#!/bin/sh\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        let env = Env {
            path: vec![dir.path().to_path_buf()],
            visual: None,
            editor: None,
            terminal: None,
            kind: TerminalKind::Emulator,
        };
        (dir, env)
    }

    mod tempdir {
        use std::path::{Path, PathBuf};
        pub struct Dir(PathBuf);
        impl Dir {
            pub fn new() -> Self {
                let p =
                    std::env::temp_dir().join(format!("hb-editor-cmd-{}", uuid::Uuid::new_v4()));
                std::fs::create_dir_all(&p).unwrap();
                Self(p)
            }
            pub fn path(&self) -> &Path {
                &self.0
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn a_gui_editor_runs_by_itself() {
        let (_d, env) = bin(&["gedit", "kitty"]);
        let e = resolve("gedit --wait", &env).unwrap();
        assert_eq!(e.name, "gedit");
        assert_eq!(e.terminal, None);
        assert_eq!(e.argv, ["gedit", "--wait"]);
    }

    #[test]
    fn a_terminal_editor_opens_in_a_terminal() {
        let (_d, env) = bin(&["nvim", "kitty", "xterm"]);
        let e = resolve("nvim", &env).unwrap();
        assert_eq!(e.name, "Neovim");
        assert_eq!(e.terminal.as_ref().unwrap().name, "Kitty");
        let (_d, env) = bin(&["nvim"]);
        assert_eq!(resolve("nvim", &env), Err(Problem::NoTerminal));
    }

    #[test]
    fn terminal_follows_the_variable_then_the_order() {
        let (_d, mut env) = bin(&["vim", "kitty", "foot", "alacritty"]);
        env.terminal = Some("alacritty".into());
        let t = resolve("vim", &env).unwrap().terminal.unwrap();
        assert_eq!(
            (t.name.as_str(), &t.argv[..]),
            ("Alacritty", &["alacritty".to_string(), "-e".into()][..])
        );
        // An unknown terminal in $TERMINAL takes -e; one that is not installed is skipped.
        env.terminal = Some("myterm --class mail".into());
        assert_eq!(
            resolve("vim", &env).unwrap().terminal.unwrap().name,
            "Kitty"
        );
        let (_d2, mut env) = bin(&["vim", "myterm"]);
        env.terminal = Some("myterm --class mail".into());
        let t = resolve("vim", &env).unwrap().terminal.unwrap();
        assert_eq!(t.argv, ["myterm", "--class", "mail", "-e"]);
    }

    #[test]
    fn emacs_needs_a_terminal_only_without_a_window() {
        let (_d, env) = bin(&["emacs", "emacsclient", "foot"]);
        assert_eq!(resolve("emacsclient -c", &env).unwrap().terminal, None);
        assert_eq!(resolve("emacs", &env).unwrap().terminal, None);
        assert_eq!(
            resolve("emacs -nw", &env).unwrap().terminal.unwrap().name,
            "foot"
        );
        assert_eq!(resolve("emacsclient -t", &env).unwrap().name, "Emacs");
    }

    #[test]
    fn editors_that_hand_off_need_their_wait_flag() {
        let (_d, env) = bin(&["code", "kate", "open"]);
        assert_eq!(
            resolve("code", &env),
            Err(Problem::NoWait {
                fix: "code --wait".into()
            })
        );
        assert!(resolve("code -w", &env).is_ok());
        assert!(resolve("code --new-window --wait", &env).is_ok());
        assert_eq!(
            resolve("kate", &env),
            Err(Problem::NoWait {
                fix: "kate --block".into()
            })
        );
        assert_eq!(
            resolve("open -t", &env),
            Err(Problem::NoWait {
                fix: "open -W -t".into()
            })
        );
        assert!(resolve("open -W -t", &env).is_ok());
    }

    #[test]
    fn missing_programs_and_bad_input_are_named() {
        let (_d, env) = bin(&["nano", "xterm"]);
        assert_eq!(
            resolve("nvm", &env),
            Err(Problem::NotFound {
                program: "nvm".into()
            })
        );
        assert_eq!(
            resolve("/no/such/editor", &env),
            Err(Problem::NotFound {
                program: "/no/such/editor".into()
            })
        );
        assert_eq!(resolve("nano 'open quote", &env), Err(Problem::Unreadable));
        assert_eq!(resolve("   ", &env), Err(Problem::Empty));
        // A file without the run bit is not a program.
        let plain = _d.path().join("notes");
        fs::write(&plain, "").unwrap();
        assert!(matches!(
            resolve(&plain.display().to_string(), &env),
            Err(Problem::NotFound { .. })
        ));
    }

    #[test]
    fn an_empty_command_is_visual_then_editor() {
        let (_d, mut env) = bin(&["nano", "gedit", "xterm"]);
        env.editor = Some("nano".into());
        let e = resolve("", &env).unwrap();
        assert_eq!((e.name.as_str(), e.from_env), ("nano", Some("$EDITOR")));
        env.visual = Some("gedit -w".into());
        assert_eq!(resolve("", &env).unwrap().from_env, Some("$VISUAL"));
        // The field wins over both.
        assert_eq!(resolve("nano", &env).unwrap().from_env, None);
    }

    #[test]
    fn a_path_with_spaces_reads_as_one_program() {
        let (d, env) = bin(&[]);
        let dir = d.path().join("My Editor");
        fs::create_dir_all(&dir).unwrap();
        let prog = dir.join("ed it");
        fs::write(&prog, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&prog, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let cmd = format!("\"{}\" --flag", prog.display());
        let e = resolve(&cmd, &env).unwrap();
        assert_eq!(e.argv, [prog.display().to_string(), "--flag".into()]);
        assert_eq!(e.name, "ed it");
    }

    #[test]
    fn the_launch_wraps_the_editor_and_puts_the_file_last() {
        let (_d, env) = bin(&["vim", "wezterm", "gedit"]);
        let file = Path::new("/tmp/m.eml");
        let status = Path::new("/tmp/m.status");
        let vim = resolve("vim -u NONE", &env).unwrap();
        let argv = launch(&vim, file, status);
        assert!(argv[0].ends_with("/wezterm"));
        assert_eq!(&argv[1..4], ["start", "--", "/bin/sh"]);
        assert_eq!(
            &argv[argv.len() - 5..],
            ["/tmp/m.status", "vim", "-u", "NONE", "/tmp/m.eml"]
        );
        let gedit = resolve("gedit -w", &env).unwrap();
        assert_eq!(
            launch(&gedit, file, status)[..5],
            ["/bin/sh", "-c", WRAPPER, "sh", "/tmp/m.status"]
        );
    }

    #[test]
    fn terminal_app_gets_one_quoted_line() {
        let (_d, mut env) = bin(&["vim"]);
        env.kind = TerminalKind::TerminalApp;
        let vim = resolve("vim", &env).unwrap();
        assert_eq!(vim.terminal.as_ref().unwrap().name, "Terminal");
        let argv = launch(&vim, Path::new("/tmp/a \"b\".eml"), Path::new("/tmp/s"));
        assert_eq!(argv[0], "/usr/bin/osascript");
        // The AppleScript string escapes the quotes of the shell line.
        assert!(argv[2].contains("do script \""));
        assert!(!argv[2].contains("a \"b\""));
    }

    #[test]
    fn untrusted_commands_never_panic() {
        let (_d, env) = bin(&["vim", "xterm"]);
        for s in [
            "\"",
            "'",
            "\\",
            "\0",
            "vim \u{202e}",
            "-",
            "--",
            "   \t\n",
            "a\"b'c\\",
            "$(rm -rf ~)",
            "`x`",
            "vim; rm",
            "🙂",
        ] {
            let _ = resolve(s, &env);
            let _ = serde_json::to_string(&check(s, &env)).unwrap();
        }
    }

    #[test]
    fn the_check_is_json_for_qml() {
        let (_d, env) = bin(&["vim", "kitty"]);
        let ok = serde_json::to_value(check("vim", &env)).unwrap();
        assert_eq!(ok["ok"], true);
        assert_eq!(ok["name"], "Vim");
        assert_eq!(ok["terminal"], "Kitty");
        let bad = serde_json::to_value(check("nvm", &env)).unwrap();
        assert_eq!(bad["ok"], false);
        assert_eq!(bad["problem"], "notFound");
        assert_eq!(bad["program"], "nvm");
        let (_d, env) = bin(&["code", "nvim"]);
        let wait = serde_json::to_value(check("code", &env)).unwrap();
        assert_eq!(wait["problem"], "noWait");
        assert_eq!(wait["name"], "VS Code");
        assert_eq!(wait["fix"], "code --wait");
        assert_eq!(
            serde_json::to_value(check("nvim", &env)).unwrap()["name"],
            "Neovim"
        );
        let (_d, mut env) = bin(&["gedit"]);
        env.editor = Some("gedit -w".into());
        let empty = serde_json::to_value(check("", &env)).unwrap();
        assert_eq!(empty["fromEnv"], "$EDITOR");
        assert_eq!(empty["envCommand"], "gedit -w");
        assert_eq!(
            serde_json::to_value(check("gedit -w", &env)).unwrap()["envCommand"],
            ""
        );
    }
}
