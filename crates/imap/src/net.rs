//! TCP and TLS (rustls) for both protocols, with timeouts. Network failures are
//! [`Error::Offline`]; a pinned server's other certificate is [`Blocked::TrustChanged`].
//! An IMAP connection can be compressed after sign-in (RFC 4978, [`Conn::compress`]).

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
use hyperbox_core::contract::{Blocked, Error, Result};
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, ReadBuf,
};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::pin;
use crate::settings::{Security, Server};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// The longest wait for one read or write. A large literal is read in parts, each with this
/// limit, so a slow but moving download does not time out.
const IO_TIMEOUT: Duration = Duration::from_secs(120);
const CHUNK: usize = 64 * 1024;
/// The longest line the client reads; a server that sends more is broken or hostile.
const MAX_LINE: usize = 64 * 1024 * 1024;

/// Setup, reading and sending must trust the same authorities.
pub(crate) fn default_roots() -> RootCertStore {
    roots_with_native(rustls_native_certs::load_native_certs().certs)
}

fn roots_with_native(certs: Vec<CertificateDer<'static>>) -> RootCertStore {
    let mut roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    // A missing system store or a malformed entry must leave the other roots usable.
    roots.add_parsable_certificates(certs);
    roots
}

pub(crate) fn default_tls() -> Arc<ClientConfig> {
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .expect("ring supports the default TLS versions")
            .with_root_certificates(default_roots())
            .with_no_client_auth();
    Arc::new(config)
}

pub(crate) enum Stream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
    Deflate(Box<Deflated>),
}

impl Stream {
    fn tcp(&self) -> &TcpStream {
        match self {
            Stream::Plain(s) => s,
            Stream::Tls(s) => s.get_ref().0,
            Stream::Deflate(s) => s.inner.tcp(),
        }
    }
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
            Stream::Deflate(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
            Stream::Deflate(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_flush(cx),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
            Stream::Deflate(s) => Pin::new(s.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
            Stream::Deflate(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

/// COMPRESS=DEFLATE (RFC 4978): raw DEFLATE in both directions. The inflater writes only into
/// the reader's buffer and keeps no output of its own, so the byte budget of [`Conn`] also
/// stops a stream that inflates without end (a decompression bomb): it is never inflated whole.
pub(crate) struct Deflated {
    inner: Stream,
    inflate: Decompress,
    /// Compressed bytes from the server: `input[start..end]` is not inflated yet.
    input: Vec<u8>,
    start: usize,
    end: usize,
    deflate: Compress,
    /// Compressed bytes for the server: `output[written..]` is not sent yet.
    output: Vec<u8>,
    written: usize,
}

impl Deflated {
    /// `early`: bytes that the server sent after its COMPRESS answer and the reader holds.
    fn new(inner: Stream, early: &[u8]) -> Self {
        let mut input = early.to_vec();
        let end = input.len();
        input.resize(CHUNK.max(end), 0);
        Self {
            inner,
            inflate: Decompress::new(false),
            input,
            start: 0,
            end,
            deflate: Compress::new(Compression::default(), false),
            output: Vec::new(),
            written: 0,
        }
    }

    fn poll_send(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        while self.written < self.output.len() {
            let n = ready!(Pin::new(&mut self.inner).poll_write(cx, &self.output[self.written..]))?;
            if n == 0 {
                return Poll::Ready(Err(io::ErrorKind::WriteZero.into()));
            }
            self.written += n;
        }
        Poll::Ready(Ok(()))
    }
}

fn corrupt(e: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e)
}

impl AsyncRead for Deflated {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if buf.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        loop {
            // The inflater can hold output from earlier input: take it before a new read.
            let (was_in, was_out) = (this.inflate.total_in(), this.inflate.total_out());
            let status = this
                .inflate
                .decompress(
                    &this.input[this.start..this.end],
                    buf.initialize_unfilled(),
                    FlushDecompress::None,
                )
                .map_err(corrupt)?;
            let used = (this.inflate.total_in() - was_in) as usize;
            let made = (this.inflate.total_out() - was_out) as usize;
            this.start += used;
            buf.advance(made);
            if made > 0 || status == Status::StreamEnd {
                return Poll::Ready(Ok(()));
            }
            if this.start < this.end {
                if used == 0 {
                    return Poll::Ready(Err(io::ErrorKind::InvalidData.into()));
                }
                continue;
            }
            let mut raw = ReadBuf::new(&mut this.input);
            ready!(Pin::new(&mut this.inner).poll_read(cx, &mut raw))?;
            (this.start, this.end) = (0, raw.filled().len());
            if this.end == 0 {
                // The connection closed: the reader sees its end.
                return Poll::Ready(Ok(()));
            }
        }
    }
}

impl AsyncWrite for Deflated {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        ready!(this.poll_send(cx))?;
        this.output.clear();
        this.written = 0;
        let mut used = 0;
        // A sync flush per write: the server must be able to read each command at once. It is
        // complete when the output has room left after all input is in.
        loop {
            this.output.reserve(buf.len() - used + 64);
            let was = this.deflate.total_in();
            this.deflate
                .compress_vec(&buf[used..], &mut this.output, FlushCompress::Sync)
                .map_err(corrupt)?;
            used += (this.deflate.total_in() - was) as usize;
            if used == buf.len() && this.output.len() < this.output.capacity() {
                return Poll::Ready(Ok(buf.len()));
            }
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        ready!(this.poll_send(cx))?;
        Pin::new(&mut this.inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        ready!(this.poll_send(cx))?;
        Pin::new(&mut this.inner).poll_shutdown(cx)
    }
}

/// A buffered connection to one server, plain until [`Conn::start_tls`] when the server uses
/// STARTTLS. Every read takes from a byte budget that the protocol sets per command or reply
/// ([`Conn::set_budget`]), so a server cannot make the client read without end.
pub(crate) struct Conn {
    io: BufReader<Stream>,
    host: String,
    tls: Arc<ClientConfig>,
    /// The ALPN protocol id (RFC 7301) to offer, if any.
    alpn: Option<&'static [u8]>,
    budget: usize,
    /// The client stopped reading in the middle of an answer that was too large: the next bytes
    /// are the rest of it, so this connection gives no more answers (`too_large`).
    cut: bool,
}

impl Conn {
    pub(crate) async fn open(
        server: &Server,
        tls: Arc<ClientConfig>,
        alpn: Option<&'static [u8]>,
    ) -> Result<Self> {
        let address = (server.host.as_str(), server.port);
        let tcp = timeout(CONNECT_TIMEOUT, TcpStream::connect(address))
            .await
            .map_err(|_| offline(&server.host, "connect timed out"))?
            .map_err(|e| offline(&server.host, e))?;
        let conn = Self {
            io: BufReader::new(Stream::Plain(tcp)),
            host: server.host.clone(),
            tls,
            alpn,
            budget: 0,
            cut: false,
        };
        match server.security {
            Security::Tls => conn.wrap_tls().await,
            Security::StartTls => Ok(conn),
        }
    }

    /// Starts TLS on a plain connection after the server agreed to STARTTLS. Bytes that came
    /// before the handshake would be unencrypted and could be injected, so they are an error.
    pub(crate) async fn start_tls(self) -> Result<Self> {
        if !self.io.buffer().is_empty() {
            return Err(Error::Rejected(format!(
                "{}: the server sent data before STARTTLS completed",
                self.host
            )));
        }
        self.wrap_tls().await
    }

    async fn wrap_tls(self) -> Result<Self> {
        let Self {
            io,
            host,
            tls,
            alpn,
            budget,
            cut,
        } = self;
        let name = ServerName::try_from(host.clone())
            .map_err(|_| Error::Invalid(format!("not a server name: {host}")))?;
        let Stream::Plain(tcp) = io.into_inner() else {
            return Err(Error::Rejected(format!("{host}: TLS is already on")));
        };
        let mut config = (*tls).clone();
        config.alpn_protocols = alpn.into_iter().map(<[u8]>::to_vec).collect();
        let stream = timeout(
            CONNECT_TIMEOUT,
            TlsConnector::from(Arc::new(config)).connect(name, tcp),
        )
        .await
        .map_err(|_| offline(&host, "TLS handshake timed out"))?
        .map_err(|e| {
            // Not offline: a retry shows the same certificate (contract v14d note).
            if pin::is_trust_changed(&e) {
                Error::Blocked {
                    reason: Blocked::TrustChanged,
                    help: None,
                }
            } else {
                offline(&host, format!("TLS: {e}"))
            }
        })?;
        Ok(Self {
            io: BufReader::new(Stream::Tls(Box::new(stream))),
            host,
            tls,
            alpn,
            budget,
            cut,
        })
    }

    /// Compresses both directions from now on, after the server's OK to `COMPRESS DEFLATE`.
    pub(crate) fn compress(self) -> Self {
        let early = self.io.buffer().to_vec();
        let Self {
            io,
            host,
            tls,
            alpn,
            budget,
            cut,
        } = self;
        let inner = io.into_inner();
        Self {
            io: BufReader::new(Stream::Deflate(Box::new(Deflated::new(inner, &early)))),
            host,
            tls,
            alpn,
            budget,
            cut,
        }
    }

    /// How many bytes the next reads may take in all, until the next call.
    pub(crate) fn set_budget(&mut self, bytes: usize) {
        self.budget = bytes;
    }

    /// False after an answer that was too large: the session must not be kept.
    pub(crate) fn usable(&self) -> bool {
        !self.cut
    }

    /// Wait without consuming a partial response. IDLE has a longer silence limit than a
    /// command in progress. Once the first byte arrives the normal framing timeouts apply.
    pub(crate) async fn readable(&mut self) -> Result<()> {
        self.check_cut()?;
        match self.io.fill_buf().await {
            Ok([]) => Err(offline(&self.host, "the server closed the connection")),
            Ok(_) => Ok(()),
            Err(e) => Err(offline(&self.host, e)),
        }
    }

    /// Reads one line, with its line end, onto `buf`.
    pub(crate) async fn read_line(&mut self, buf: &mut Vec<u8>) -> Result<()> {
        self.check_cut()?;
        let limit = self.budget.min(MAX_LINE) as u64;
        let mut limited = (&mut self.io).take(limit);
        let n = timeout(IO_TIMEOUT, limited.read_until(b'\n', buf))
            .await
            .map_err(|_| offline(&self.host, "the server stopped answering"))?
            .map_err(|e| offline(&self.host, e))?;
        self.budget -= n;
        match buf.last() {
            Some(b'\n') if n > 0 => Ok(()),
            _ if n as u64 == limit => Err(self.too_large()),
            _ => Err(offline(&self.host, "the server closed the connection")),
        }
    }

    /// Reads exactly `len` more bytes onto `buf`.
    pub(crate) async fn read_exact(&mut self, buf: &mut Vec<u8>, len: usize) -> Result<()> {
        self.check_cut()?;
        if len > self.budget {
            return Err(self.too_large());
        }
        self.budget -= len;
        let end = buf.len() + len;
        while buf.len() < end {
            let start = buf.len();
            buf.resize((start + CHUNK).min(end), 0);
            let read = timeout(IO_TIMEOUT, self.io.read_exact(&mut buf[start..]))
                .await
                .map_err(|_| offline(&self.host, "the server stopped answering"))?
                .map_err(|e| offline(&self.host, e));
            if let Err(e) = read {
                buf.truncate(start);
                return Err(e);
            }
        }
        Ok(())
    }

    /// Writes in parts, each with its own timeout, so a large message on a slow link does not
    /// time out as a whole.
    pub(crate) async fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.check_cut()?;
        let io = self.io.get_mut();
        for part in bytes.chunks(CHUNK) {
            timeout(IO_TIMEOUT, io.write_all(part))
                .await
                .map_err(|_| offline(&self.host, "the server stopped reading"))?
                .map_err(|e| offline(&self.host, e))?;
        }
        timeout(IO_TIMEOUT, io.flush())
            .await
            .map_err(|_| offline(&self.host, "the server stopped reading"))?
            .map_err(|e| offline(&self.host, e))
    }

    /// The local address as an SMTP address literal for EHLO.
    pub(crate) fn local_literal(&self) -> String {
        match self.io.get_ref().tcp().local_addr().map(|a| a.ip()) {
            Ok(std::net::IpAddr::V4(ip)) => format!("[{ip}]"),
            Ok(std::net::IpAddr::V6(ip)) => format!("[IPv6:{ip}]"),
            Err(_) => "[127.0.0.1]".into(),
        }
    }
}

impl Conn {
    /// `Rejected`, not `Server`: the budget is per command, so the same command gets the same
    /// answer again, and a retry never ends. A sync keeps retrying it (`sync.rs` makes a refused
    /// sync a server error); a queued action fails at once, and a body or a file is skipped.
    /// The connection is cut: a caller that goes on after a refused command (the next mailbox)
    /// gets this error again, and the pool does not keep it.
    fn too_large(&mut self) -> Error {
        self.cut = true;
        Error::Rejected(format!(
            "{}: the server sent an answer that is too large",
            self.host
        ))
    }

    fn check_cut(&mut self) -> Result<()> {
        if self.cut {
            return Err(self.too_large());
        }
        Ok(())
    }
}

fn offline(host: &str, cause: impl std::fmt::Display) -> Error {
    Error::Offline(format!("{host}: {cause}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_roots_supplement_mozilla_even_if_one_certificate_is_invalid() {
        let local = hyperbox_conformance::tls::localhost();
        let roots = roots_with_native(vec![CertificateDer::from(vec![0]), local.cert]);
        assert!(roots.roots.contains(&local.roots.roots[0]));
        assert!(
            webpki_roots::TLS_SERVER_ROOTS
                .iter()
                .all(|root| roots.roots.contains(root))
        );
    }
}
