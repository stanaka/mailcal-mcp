use crate::listener::LoopbackListener;
use crate::script::DeadlineStream;
use rcgen::{generate_simple_self_signed, CertifiedKey};
use rustls::crypto::ring;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
};
use std::io;
use std::sync::Arc;
use std::time::Duration;

#[expect(deprecated, reason = "test-only non-post-quantum ring provider")]
fn provider() -> rustls::crypto::CryptoProvider {
    ring::default_provider()
}

pub type ClientStream = StreamOwned<ClientConnection, DeadlineStream>;
pub type ServerStream = StreamOwned<ServerConnection, DeadlineStream>;

/// Ephemeral in-memory identity; private keys never touch disk.
pub struct Identity {
    cert: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
}

impl Identity {
    pub fn localhost() -> io::Result<Self> {
        let CertifiedKey { cert, signing_key } =
            generate_simple_self_signed(vec!["localhost".to_owned()])
                .map_err(|_| io::Error::other("test certificate generation failed"))?;
        let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(signing_key.serialize_der()));
        Ok(Self {
            cert: cert.der().clone(),
            key,
        })
    }

    pub fn cert(&self) -> CertificateDer<'static> {
        self.cert.clone()
    }

    pub fn server_config(&self) -> io::Result<Arc<ServerConfig>> {
        let config = ServerConfig::builder_with_provider(Arc::new(provider()))
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_no_client_auth()
            .with_single_cert(vec![self.cert.clone()], self.key.clone_key())
            .map_err(io::Error::other)?;
        Ok(Arc::new(config))
    }
}

/// Empty private root store trusting only the supplied exact certificate.
pub fn client_config(trusted: CertificateDer<'static>) -> io::Result<Arc<ClientConfig>> {
    let mut roots = RootCertStore::empty();
    roots.add(trusted).map_err(io::Error::other)?;
    let config = ClientConfig::builder_with_provider(Arc::new(provider()))
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

pub fn accept(
    listener: &LoopbackListener,
    config: Arc<ServerConfig>,
    timeout: Duration,
) -> io::Result<ServerStream> {
    let mut transport = DeadlineStream::accept(listener, timeout)?;
    let mut connection = ServerConnection::new(config).map_err(io::Error::other)?;
    connection.complete_io(&mut transport)?;
    Ok(StreamOwned::new(connection, transport))
}

pub fn connect(
    listener: &LoopbackListener,
    config: Arc<ClientConfig>,
    name: &str,
    timeout: Duration,
) -> io::Result<ClientStream> {
    let server_name = ServerName::try_from(name.to_owned())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid test server name"))?;
    let mut transport = DeadlineStream::connect(listener, timeout)?;
    let mut connection = ClientConnection::new(config, server_name).map_err(io::Error::other)?;
    connection.complete_io(&mut transport)?;
    Ok(StreamOwned::new(connection, transport))
}
