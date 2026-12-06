//! Plain TCP or TLS (rustls + ring) client streams for the drivers that
//! speak their own wire protocol (MongoDB, Redis). Trust: webpki roots,
//! the OS store and an optional extra CA file; `insecure` skips
//! certificate checks for self-signed dev servers.

use std::sync::Arc;
use std::time::Duration;

use rustls::ClientConfig;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use crate::core::error::DbError;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

pub trait Io: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Io for T {}

/// TLS settings from the connection string.
#[derive(Debug, Clone, Default)]
pub struct Tls {
    pub enabled: bool,
    /// `tlsAllowInvalidCertificates` / `tlsInsecure`: skip certificate and
    /// hostname verification (self-signed dev servers).
    pub insecure: bool,
    /// Extra trusted CAs (Mongo `tlsCAFile`) from a PEM file (Amazon DocumentDB's
    /// `global-bundle.pem` is in neither webpki-roots nor the OS store).
    pub ca_file: Option<String>,
}

/// Open a TCP connection to `host:port` (brackets of an IPv6 literal are
/// stripped), wrapped in TLS when `tls.enabled`.
pub async fn connect(host: &str, port: u16, tls: &Tls) -> Result<Box<dyn Io>, DbError> {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let addr = format!("{bare}:{port}");
    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(&addr))
        .await
        .map_err(|_| DbError::new(format!("timed out connecting to {host}:{port}")))?
        .map_err(|e| DbError::with_source(format!("cannot connect to {host}:{port}: {e}"), e))?;
    let _ = tcp.set_nodelay(true);
    if !tls.enabled {
        return Ok(Box::new(tcp));
    }
    let name = ServerName::try_from(bare.to_string())
        .map_err(|e| DbError::with_source(format!("invalid TLS server name {host}"), e))?;
    let stream = tokio::time::timeout(
        CONNECT_TIMEOUT,
        TlsConnector::from(tls_config(tls)?).connect(name, tcp),
    )
    .await
    .map_err(|_| DbError::new(format!("TLS handshake with {host}:{port} timed out")))?
    .map_err(|e| DbError::with_source(format!("TLS handshake failed: {e}"), e))?;
    Ok(Box::new(stream))
}

fn tls_config(tls: &Tls) -> Result<Arc<ClientConfig>, DbError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| DbError::with_source("TLS setup failed", e))?;
    let config = if tls.insecure {
        builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAny(provider)))
            .with_no_client_auth()
    } else {
        let mut roots = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        // OS store too: private CAs of company / cloud deployments.
        for cert in rustls_native_certs::load_native_certs().certs {
            let _ = roots.add(cert);
        }
        if let Some(path) = &tls.ca_file {
            for cert in ca_file_certs(path)? {
                roots
                    .add(cert)
                    .map_err(|e| DbError::with_source(format!("bad CA certificate in {path}"), e))?;
            }
        }
        builder.with_root_certificates(roots).with_no_client_auth()
    };
    Ok(Arc::new(config))
}

/// The certificates of a PEM CA bundle (`~` = home directory).
fn ca_file_certs(path: &str) -> Result<Vec<CertificateDer<'static>>, DbError> {
    use rustls::pki_types::pem::PemObject;
    let full = match path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        Some(rest) => std::env::home_dir().map(|h| h.join(rest)).unwrap_or_else(|| path.into()),
        None => std::path::PathBuf::from(path),
    };
    let certs = CertificateDer::pem_file_iter(&full)
        .and_then(|it| it.collect::<Result<Vec<_>, _>>())
        .map_err(|e| DbError::new(format!("cannot read CA file {}: {e}", full.display())))?;
    if certs.is_empty() {
        return Err(DbError::new(format!("CA file {} holds no certificates", full.display())));
    }
    Ok(certs)
}

/// `insecure`: accept any certificate, but still check
/// the handshake signatures (the session stays encrypted).
#[derive(Debug)]
struct AcceptAny(Arc<CryptoProvider>);

impl ServerCertVerifier for AcceptAny {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}
