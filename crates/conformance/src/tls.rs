//! A self-signed certificate for `localhost`, made per test run: the fake servers present it
//! and the client trusts only it.

use std::sync::Arc;

use hyperbox_imap::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use hyperbox_imap::rustls::server::{ClientHello, ResolvesServerCert};
use hyperbox_imap::rustls::sign::CertifiedKey;
use hyperbox_imap::rustls::{self, ClientConfig, RootCertStore, ServerConfig};

pub struct Tls {
    /// The servers' certificate (a pinned client's fingerprint is of these bytes).
    pub cert: CertificateDer<'static>,
    pub client: Arc<ClientConfig>,
    /// Only the test certificate, for `setup::check_with_roots`.
    pub roots: RootCertStore,
    pub server: Arc<ServerConfig>,
}

pub fn localhost() -> Tls {
    let certified = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    let key = certified.signing_key.serialize_der();
    make(certified, key, rustls::DEFAULT_VERSIONS)
}

/// As [`localhost`], with a server that speaks only TLS 1.2: its resumption uses session ids,
/// not the TLS 1.3 tickets.
pub fn localhost_tls12() -> Tls {
    let certified = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    let key = certified.signing_key.serialize_der();
    make(certified, key, &[&rustls::version::TLS12])
}

/// A server that shows its certificate but signs with another key: it cannot prove it holds
/// the certificate's key (a man in the middle with a copy of a public certificate).
pub fn without_its_key() -> Tls {
    let certified = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    let other = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    make(
        certified,
        other.signing_key.serialize_der(),
        rustls::DEFAULT_VERSIONS,
    )
}

fn make(
    certified: rcgen::CertifiedKey<rcgen::KeyPair>,
    key: Vec<u8>,
    versions: &[&'static rustls::SupportedProtocolVersion],
) -> Tls {
    let cert = CertificateDer::from(certified.cert.der().to_vec());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key));
    let provider = Arc::new(rustls::crypto::ring::default_provider());

    let mut roots = RootCertStore::empty();
    roots.add(cert.clone()).unwrap();
    let client = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots.clone())
        .with_no_client_auth();
    // `CertifiedKey::new` does not compare the key with the certificate, as `with_single_cert`
    // does, so `without_its_key` can be served.
    let signing_key = provider.key_provider.load_private_key(key).unwrap();
    let shown = Arc::new(CertifiedKey::new(vec![cert.clone()], signing_key));
    let mut server = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(versions)
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(Shows(shown)));
    server.alpn_protocols = vec![b"imap".to_vec(), b"smtp".to_vec()];
    Tls {
        cert,
        client: Arc::new(client),
        roots,
        server: Arc::new(server),
    }
}

#[derive(Debug)]
struct Shows(Arc<CertifiedKey>);

impl ResolvesServerCert for Shows {
    fn resolve(&self, _hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(Arc::clone(&self.0))
    }
}
