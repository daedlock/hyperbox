//! NOTIFY (RFC 5465) and COMPRESS=DEFLATE (RFC 4978) against a scripted fake server:
//! one connection watches every folder, a server that offers an extension and then refuses it,
//! a cut connection, and a decompression bomb.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress};
use hyperbox_core::contract::Error;
use hyperbox_core::contract::model::MailSemantics;
use hyperbox_core::contract::source::{MailSource, PushKind};
use hyperbox_imap::{ImapLimits, ImapSource};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

use hyperbox_conformance::imap::PASSWORD;
use hyperbox_conformance::servers::{Mode, closed_port, password, settings, source};
use hyperbox_conformance::tls::{Tls, localhost};

const DEADLINE: Duration = Duration::from_secs(10);

/// What the server sends in one IDLE after its `+`.
enum Idle {
    /// These lines, then it waits for DONE.
    Send(Vec<&'static str>),
    /// These lines, then it closes the connection.
    Cut(Vec<&'static str>),
}

#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Ok,
    /// NO: the server offered the extension and then refuses it.
    No,
    /// Half of the compressed answer, then the connection closes.
    Cut,
    /// A line that inflates to 1 GiB.
    Bomb,
}

#[derive(Clone, Copy)]
struct Script {
    capabilities: &'static str,
    compress: Answer,
    list: Answer,
    notify: Answer,
    /// The n-th IDLE of the server, over all its connections.
    idle: fn(usize) -> Idle,
}

impl Script {
    fn new(capabilities: &'static str) -> Self {
        Self {
            capabilities,
            compress: Answer::Ok,
            list: Answer::Ok,
            notify: Answer::Ok,
            idle: |_| Idle::Send(Vec::new()),
        }
    }
}

struct Fake {
    address: SocketAddr,
    log: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    async fn start(tls: &Tls, script: Script) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let acceptor = TlsAcceptor::from(tls.server.clone());
        let log = Arc::new(Mutex::new(Vec::new()));
        let idles = Arc::new(AtomicUsize::new(0));
        tokio::spawn({
            let log = log.clone();
            async move {
                while let Ok((tcp, _)) = listener.accept().await {
                    let (acceptor, log, idles) = (acceptor.clone(), log.clone(), idles.clone());
                    tokio::spawn(async move {
                        if let Ok(io) = acceptor.accept(tcp).await {
                            serve(Peer::new(io), script, log, idles).await;
                        }
                    });
                }
            }
        });
        Self { address, log }
    }

    fn logged(&self, prefix: &str) -> usize {
        let log = self.log.lock().unwrap();
        log.iter().filter(|c| c.starts_with(prefix)).count()
    }

    fn source(&self, tls: &Tls) -> ImapSource {
        let config = settings((self.address, Mode::Tls), (closed_port(), Mode::Tls));
        // Microsoft's cap of 3 leaves one IDLE connection: IDLE alone watches one folder.
        let semantics = MailSemantics {
            max_connections: 3,
            ..MailSemantics::folders()
        };
        let traffic = ImapLimits {
            bytes: None,
            commands: None,
        };
        source(config, password(PASSWORD), tls).with_limits(&semantics, traffic)
    }
}

/// The server end of one connection, with DEFLATE after COMPRESS.
struct Peer {
    io: TlsStream<TcpStream>,
    plain: Vec<u8>,
    inflate: Option<Decompress>,
    deflate: Option<Compress>,
}

impl Peer {
    fn new(io: TlsStream<TcpStream>) -> Self {
        Self {
            io,
            plain: Vec::new(),
            inflate: None,
            deflate: None,
        }
    }

    async fn line(&mut self) -> Option<String> {
        loop {
            if let Some(end) = self.plain.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = self.plain.drain(..=end).collect();
                return Some(String::from_utf8_lossy(&line).trim_end().to_owned());
            }
            let mut raw = vec![0; 64 * 1024];
            let n = self.io.read(&mut raw).await.ok().filter(|&n| n > 0)?;
            let Some(inflate) = &mut self.inflate else {
                self.plain.extend_from_slice(&raw[..n]);
                continue;
            };
            let mut input = &raw[..n];
            while !input.is_empty() {
                let mut out = Vec::with_capacity(64 * 1024);
                let was = inflate.total_in();
                inflate
                    .decompress_vec(input, &mut out, FlushDecompress::None)
                    .expect("the client sends DEFLATE after COMPRESS");
                input = &input[(inflate.total_in() - was) as usize..];
                self.plain.extend_from_slice(&out);
            }
        }
    }

    fn encode(&mut self, text: &[u8]) -> Vec<u8> {
        let Some(deflate) = &mut self.deflate else {
            return text.to_vec();
        };
        deflated(deflate, text)
    }

    async fn send(&mut self, text: &str) {
        let bytes = self.encode(text.as_bytes());
        self.send_raw(&bytes).await;
    }

    async fn send_raw(&mut self, bytes: &[u8]) {
        let _ = self.io.write_all(bytes).await;
        let _ = self.io.flush().await;
    }
}

/// `text` as DEFLATE blocks with a sync flush: the reader can inflate it at once.
fn deflated(deflate: &mut Compress, text: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut used = 0;
    loop {
        out.reserve(text.len() - used + 64);
        let was = deflate.total_in();
        deflate
            .compress_vec(&text[used..], &mut out, FlushCompress::Sync)
            .unwrap();
        used += (deflate.total_in() - was) as usize;
        if used == text.len() && out.len() < out.capacity() {
            return out;
        }
    }
}

async fn serve(
    mut peer: Peer,
    script: Script,
    log: Arc<Mutex<Vec<String>>>,
    idles: Arc<AtomicUsize>,
) {
    peer.send("* OK fake IMAP ready\r\n").await;
    while let Some(line) = peer.line().await {
        let (tag, command) = line.split_once(' ').unwrap_or((&line, ""));
        let (tag, command) = (tag.to_owned(), command.to_ascii_uppercase());
        log.lock().unwrap().push(command.clone());
        let ok = format!("{tag} OK done\r\n");
        if command == "CAPABILITY" {
            let caps = script.capabilities;
            peer.send(&format!("* CAPABILITY IMAP4rev1 {caps}\r\n{ok}"))
                .await;
        } else if command.starts_with("COMPRESS") {
            if script.compress == Answer::No {
                peer.send(&format!("{tag} NO not now\r\n")).await;
                continue;
            }
            peer.send(&ok).await;
            peer.inflate = Some(Decompress::new(false));
            peer.deflate = Some(Compress::new(Compression::default(), false));
        } else if command.starts_with("LIST") {
            let answer = format!("* LIST () \"/\" INBOX\r\n* LIST () \"/\" Archive\r\n{ok}");
            if script.list == Answer::Cut {
                let bytes = peer.encode(answer.as_bytes());
                peer.send_raw(&bytes[..bytes.len() / 2]).await;
                return;
            }
            peer.send(&answer).await;
        } else if command.starts_with("NOTIFY") {
            match script.notify {
                Answer::No => {
                    peer.send(&format!("{tag} NO [BADEVENT] not here\r\n"))
                        .await
                }
                Answer::Bomb => {
                    peer.send("* STATUS INBOX (MESSAGES ").await;
                    // Self-contained blocks that end on a byte: they can follow each other.
                    let mut fresh = Compress::new(Compression::default(), false);
                    let block = deflated(&mut fresh, &vec![b'a'; 1 << 20]);
                    for _ in 0..1024 {
                        if peer.io.write_all(&block).await.is_err() {
                            return;
                        }
                    }
                    return;
                }
                Answer::Ok | Answer::Cut => peer.send(&ok).await,
            }
        } else if command == "IDLE" {
            peer.send("+ idling\r\n").await;
            let (lines, cut) = match (script.idle)(idles.fetch_add(1, Ordering::SeqCst)) {
                Idle::Send(lines) => (lines, false),
                Idle::Cut(lines) => (lines, true),
            };
            for line in lines {
                peer.send(line).await;
            }
            if cut {
                return;
            }
            match peer.line().await {
                Some(done) if done.eq_ignore_ascii_case("DONE") => peer.send(&ok).await,
                _ => return,
            }
        } else if command.starts_with("EXAMINE") {
            let answer = "* 0 EXISTS\r\n* OK [UIDVALIDITY 1] v\r\n* OK [UIDNEXT 1] n\r\n";
            peer.send(&format!("{answer}{tag} OK [READ-ONLY] done\r\n"))
                .await;
        } else {
            peer.send(&ok).await;
        }
    }
}

fn folders(names: &[&str]) -> Vec<String> {
    names.iter().map(|&n| n.to_owned()).collect()
}

/// Runs `watch` until `changed` has `count` names or the watch ends, and gives both.
async fn watch_until(
    source: &ImapSource,
    watched: &[String],
    count: usize,
) -> (Vec<String>, Option<hyperbox_core::contract::Result<()>>) {
    let seen = Mutex::new(Vec::new());
    let changed = |folder: &str| seen.lock().unwrap().push(folder.to_owned());
    let enough = async {
        while seen.lock().unwrap().len() < count {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let ended = timeout(DEADLINE, async {
        tokio::select! {
            result = source.watch(watched, &changed) => Some(result),
            () = enough => None,
        }
    })
    .await
    .expect("the watch reports in time");
    (seen.into_inner().unwrap(), ended)
}

#[tokio::test]
async fn notify_watches_every_folder_on_one_connection() {
    let tls = localhost();
    let mut script = Script::new("IDLE NOTIFY");
    script.idle = |_| {
        Idle::Send(vec![
            "* STATUS Archive (MESSAGES 2 UIDNEXT 3)\r\n",
            "* STATUS \"Lists/Rust\" (MESSAGES 1)\r\n",
            "* XNEWEVENT (strange)\r\n",
        ])
    };
    let fake = Fake::start(&tls, script).await;
    let source = fake.source(&tls);
    // The cap leaves one IDLE connection, and NOTIFY needs no more.
    let push = source.connect().await.unwrap().push;
    assert_eq!(push, PushKind::Idle { many: true });

    let (seen, ended) = watch_until(&source, &folders(&["INBOX", "Archive"]), 6).await;
    assert!(ended.is_none(), "{ended:?}");
    // First the gap after NOTIFY SET, then one event per folder; a folder that is not watched
    // is named as it is, and an event that names no folder reports every watched one.
    let expected = [
        "INBOX",
        "Archive",
        "Archive",
        "Lists/Rust",
        "INBOX",
        "Archive",
    ];
    assert_eq!(seen, expected);
    assert_eq!(fake.logged("NOTIFY SET"), 1);
    assert_eq!(fake.logged("IDLE"), 1);
    assert_eq!(fake.logged("EXAMINE"), 0);
}

#[tokio::test]
async fn a_cut_notify_connection_is_offline() {
    let tls = localhost();
    let mut script = Script::new("IDLE NOTIFY");
    script.idle = |_| Idle::Cut(vec!["* STATUS INBOX (MESSAGES 1)\r\n"]);
    let fake = Fake::start(&tls, script).await;
    let source = fake.source(&tls);
    source.connect().await.unwrap();

    let (seen, ended) = watch_until(&source, &folders(&["INBOX"]), usize::MAX).await;
    assert_eq!(seen, ["INBOX", "INBOX"]);
    let result = ended.expect("the watch ends");
    assert!(matches!(&result, Err(Error::Offline(_))), "{result:?}");
}

#[tokio::test]
async fn an_overflow_sets_notify_again() {
    let tls = localhost();
    let mut script = Script::new("IDLE NOTIFY");
    script.idle = |n| match n {
        0 => Idle::Send(vec!["* OK [NOTIFICATIONOVERFLOW] too many events\r\n"]),
        _ => Idle::Send(Vec::new()),
    };
    let fake = Fake::start(&tls, script).await;
    let source = fake.source(&tls);
    source.connect().await.unwrap();

    // The second NOTIFY SET reports the Inbox again: the dropped events are synced.
    let (seen, ended) = watch_until(&source, &folders(&["INBOX"]), 2).await;
    assert!(ended.is_none(), "{ended:?}");
    assert_eq!(seen, ["INBOX", "INBOX"]);
    assert_eq!(fake.logged("NOTIFY SET"), 2);
}

#[tokio::test]
async fn a_refused_notify_falls_back_to_idle_per_folder() {
    let tls = localhost();
    let mut script = Script::new("IDLE NOTIFY");
    script.notify = Answer::No;
    script.idle = |_| Idle::Send(vec!["* 1 EXISTS\r\n"]);
    let fake = Fake::start(&tls, script).await;
    let source = fake.source(&tls);
    source.connect().await.unwrap();

    let (seen, ended) = watch_until(&source, &folders(&["INBOX", "Archive"]), 2).await;
    assert!(ended.is_none(), "{ended:?}");
    assert_eq!(seen, ["INBOX", "INBOX"]);
    assert_eq!(fake.logged("NOTIFY SET"), 1);
    assert_eq!(fake.logged("EXAMINE \"INBOX\""), 1);
    assert_eq!(
        fake.logged("EXAMINE"),
        1,
        "one IDLE connection: the Inbox only"
    );
    // The source remembers: the engine watches the Inbox alone from now on.
    let push = source.connect().await.unwrap().push;
    assert_eq!(push, PushKind::Idle { many: false });
}

#[tokio::test]
async fn a_compressed_session_reads_folders() {
    let tls = localhost();
    let fake = Fake::start(&tls, Script::new("COMPRESS=DEFLATE")).await;
    let folders = timeout(DEADLINE, fake.source(&tls).folders())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(folders.len(), 2, "{folders:?}");
    assert_eq!(fake.logged("COMPRESS DEFLATE"), 1);
    // The server read LIST through its inflater.
    assert_eq!(fake.logged("LIST"), 1);
}

#[tokio::test]
async fn a_refused_compress_keeps_the_plain_session() {
    let tls = localhost();
    let mut script = Script::new("COMPRESS=DEFLATE");
    script.compress = Answer::No;
    let fake = Fake::start(&tls, script).await;
    let folders = timeout(DEADLINE, fake.source(&tls).folders())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(folders.len(), 2, "{folders:?}");
    assert_eq!(fake.logged("COMPRESS DEFLATE"), 1);
}

#[tokio::test]
async fn a_compressed_answer_cut_mid_stream_is_offline() {
    let tls = localhost();
    let mut script = Script::new("COMPRESS=DEFLATE");
    script.list = Answer::Cut;
    let fake = Fake::start(&tls, script).await;
    let result = timeout(DEADLINE, fake.source(&tls).folders())
        .await
        .unwrap();
    assert!(matches!(&result, Err(Error::Offline(_))), "{result:?}");
    assert_eq!(fake.logged("COMPRESS DEFLATE"), 1);
}

/// 1 GiB of inflated text from about 1 MiB on the wire: the client stops at the 1 MiB budget
/// of NOTIFY SET's answer and never inflates the rest. The answer is refused as too large (a
/// retry gets it again), so the source watches with IDLE, on a new connection.
#[tokio::test]
async fn a_decompression_bomb_is_refused() {
    let tls = localhost();
    let mut script = Script::new("COMPRESS=DEFLATE IDLE NOTIFY");
    script.notify = Answer::Bomb;
    script.idle = |_| Idle::Send(vec!["* 1 EXISTS\r\n"]);
    let fake = Fake::start(&tls, script).await;
    let source = fake.source(&tls);
    source.connect().await.unwrap();

    let (seen, ended) = watch_until(&source, &folders(&["INBOX"]), 1).await;
    assert!(ended.is_none(), "{ended:?}");
    assert_eq!(seen, ["INBOX"]);
    assert_eq!(fake.logged("NOTIFY SET"), 1);
    let push = source.connect().await.unwrap().push;
    assert_eq!(push, PushKind::Idle { many: false });
    assert_eq!(fake.logged("NOTIFY SET"), 1, "NOTIFY is not asked again");
}
