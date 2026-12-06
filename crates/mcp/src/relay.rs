//! `hyperbox mcp --key <key>`: the command an agent runs. It speaks MCP on its standard input and
//! output and relays both ways to the running Hyperbox's agent socket. When no Hyperbox runs,
//! it starts one in the background and waits for it. The key goes only to the socket: never to
//! a log or an error text.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use hyperbox_core::ipc::SocketPath;

use crate::server::{BAD_KEY, HELLO, OFF, OK, SOCKET};

/// How long the relay waits for a Hyperbox it started.
const START_WAIT: Duration = Duration::from_secs(60);

/// The key from `mcp --key <key>` (or `--key=<key>`) in the arguments after the binary.
pub fn key_argument(args: &[String]) -> Option<String> {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--key" {
            return args.next().cloned();
        }
        if let Some(key) = arg.strip_prefix("--key=") {
            return Some(key.to_owned());
        }
    }
    None
}

/// Runs the relay; the exit code. `start`: the command that starts Hyperbox in the background.
pub fn run(home: &Path, key: &str, start: Command) -> i32 {
    match relay(home, key, start) {
        Ok(()) => 0,
        Err(text) => {
            eprintln!("hyperbox mcp: {text}");
            1
        }
    }
}

fn relay(home: &Path, key: &str, start: Command) -> Result<(), String> {
    let stream = connect(home, start)?;
    let mut hello = stream
        .try_clone()
        .map_err(|e| format!("Hyperbox did not answer: {e}"))?;
    hello
        .write_all(format!("{HELLO} {key}\n").as_bytes())
        .map_err(|e| format!("Hyperbox did not answer: {e}"))?;
    let mut answer = String::new();
    BufReader::new(
        stream
            .try_clone()
            .map_err(|e| format!("Hyperbox did not answer: {e}"))?,
    )
    .take(64)
    .read_line(&mut answer)
    .map_err(|e| format!("Hyperbox did not answer: {e}"))?;
    match answer.trim_end() {
        OK => {}
        OFF => {
            return Err(
                "agent access is off. Turn on “Allow agents to connect” in Hyperbox › \
                 Settings › AI, then start the agent again."
                    .into(),
            );
        }
        BAD_KEY => {
            return Err(
                "Hyperbox does not know this key: it is wrong, or the agent was \
                 removed or got a new key. Make a new command in Hyperbox › Settings › AI."
                    .into(),
            );
        }
        _ => return Err("Hyperbox did not answer as expected.".into()),
    }
    let mut to_hyperbox = stream
        .try_clone()
        .map_err(|e| format!("Hyperbox did not answer: {e}"))?;
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut to_hyperbox);
        let _ = to_hyperbox.shutdown(std::net::Shutdown::Write);
    });
    let mut from_hyperbox = stream;
    let mut out = std::io::stdout().lock();
    let mut buffer = [0u8; 16 * 1024];
    loop {
        match from_hyperbox.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(n) => {
                if out
                    .write_all(&buffer[..n])
                    .and_then(|()| out.flush())
                    .is_err()
                {
                    return Ok(());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(format!("the connection to Hyperbox ended: {e}")),
        }
    }
}

fn connect(home: &Path, mut start: Command) -> Result<UnixStream, String> {
    std::fs::create_dir_all(home).map_err(|e| format!("the profile's folder: {e}"))?;
    let endpoint =
        SocketPath::new(home, SOCKET).map_err(|e| format!("the profile's folder: {e}"))?;
    let path = &endpoint.path;
    if let Ok(stream) = UnixStream::connect(path) {
        return Ok(stream);
    }
    start
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Hyperbox is not running, and it did not start: {e}"))?;
    let deadline = Instant::now() + START_WAIT;
    loop {
        if let Ok(stream) = UnixStream::connect(path) {
            return Ok(stream);
        }
        if Instant::now() > deadline {
            return Err(
                "Hyperbox did not start in time. Open Hyperbox, then start the agent \
                 again."
                    .into(),
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_comes_from_either_spelling() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            key_argument(&args(&["mcp", "--key", "hbk_a"])),
            Some("hbk_a".into())
        );
        assert_eq!(
            key_argument(&args(&["mcp", "--key=hbk_b"])),
            Some("hbk_b".into())
        );
        assert_eq!(key_argument(&args(&["mcp"])), None);
    }
}
