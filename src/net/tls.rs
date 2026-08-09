//! TLS transport backed by rustls and the platform certificate store.

use core::marker::PhantomData;
use std::io::{Read as _, Write as _};
use std::sync::{Arc, OnceLock};

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

use crate::net::socket::TcpSocket;
use crate::{ErrorKind, OrtResult, Read, Write, ort_err, ort_error};

pub struct TlsStream<T = TcpSocket> {
    inner: StreamOwned<ClientConnection, std::net::TcpStream>,
    _transport: PhantomData<T>,
}

impl TlsStream<TcpSocket> {
    pub fn connect(tcp: TcpSocket, host: &str) -> OrtResult<Self> {
        let server_name = ServerName::try_from(host.to_string())
            .map_err(|_| ort_error(ErrorKind::TlsHandshakeFailed, "invalid server name"))?;
        let conn = ClientConnection::new(client_config()?, server_name)
            .map_err(|err| ort_err(ErrorKind::TlsHandshakeFailed, err.to_string().into()))?;
        Ok(Self {
            inner: StreamOwned::new(conn, tcp.into_inner()),
            _transport: PhantomData,
        })
    }
}

impl<T> Read for TlsStream<T> {
    fn read(&mut self, buf: &mut [u8]) -> OrtResult<usize> {
        self.inner
            .read(buf)
            .map_err(|err| ort_err(ErrorKind::TlsReadFailed, err.to_string().into()))
    }
}

impl<T> Write for TlsStream<T> {
    fn write(&mut self, buf: &[u8]) -> OrtResult<usize> {
        self.inner
            .write(buf)
            .map_err(|err| ort_err(ErrorKind::TlsWriteFailed, err.to_string().into()))
    }

    fn flush(&mut self) -> OrtResult<()> {
        self.inner
            .flush()
            .map_err(|err| ort_err(ErrorKind::TlsWriteFailed, err.to_string().into()))
    }
}

fn client_config() -> OrtResult<Arc<ClientConfig>> {
    static CONFIG: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(build_client_config)
        .clone()
        .map_err(|err| ort_err(ErrorKind::TlsHandshakeFailed, err.into()))
}

fn build_client_config() -> Result<Arc<ClientConfig>, String> {
    let mut roots = RootCertStore::empty();
    let certs = rustls_native_certs::load_native_certs();
    let (added, _ignored) = roots.add_parsable_certificates(certs.certs);
    if added == 0 {
        let details = certs
            .errors
            .first()
            .map(ToString::to_string)
            .unwrap_or_else(|| "no usable root certificates".to_string());
        return Err(details);
    }

    let provider = rustls::crypto::ring::default_provider();
    let config = ClientConfig::builder_with_provider(provider.into())
        .with_safe_default_protocol_versions()
        .map_err(|err| err.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}
