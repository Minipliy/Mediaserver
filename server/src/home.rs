//! The shortcut at home: besides its usual address (behind a VPS, say) the
//! server can listen in the home network, encrypted with a certificate of its
//! own. Apps learn the address and the certificate's fingerprint through the
//! usual, already trusted connection (`GET /v1/home`) and, on the same Wi-Fi,
//! talk to the server directly: as fast as the network at home instead of the
//! home connection's upload, and still encrypted.
//!
//! Switched on with `MINIPLY_HOME_BIND`, e.g. `0.0.0.0:8443`. The address apps
//! should use is found by itself; `MINIPLY_HOME_ADDRESS` (`192.168.178.42:8443`)
//! sets it when that guess is wrong.

use crate::ApiError;
use axum::Json;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    net::{IpAddr, SocketAddr, UdpSocket},
    path::Path,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsAcceptor, server::TlsStream};

/// What apps need to find and trust the server at home.
struct Route {
    address: String,
    fingerprint: String,
}

static ROUTE: OnceLock<Route> = OnceLock::new();

/// GET /v1/home: `{address, fingerprint}`; 404 while the shortcut is off.
pub async fn route() -> Result<Json<Value>, ApiError> {
    let route = ROUTE.get().ok_or_else(ApiError::not_found)?;
    Ok(Json(
        json!({"address": route.address, "fingerprint": route.fingerprint}),
    ))
}

/// A listener that hands axum only connections whose TLS handshake succeeded.
pub struct Listener {
    tcp: TcpListener,
    tls: TlsAcceptor,
}

impl axum::serve::Listener for Listener {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let Ok((stream, remote)) = self.tcp.accept().await else {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            };
            // A device that opens a connection and says nothing must not block the others for long.
            match tokio::time::timeout(Duration::from_secs(10), self.tls.accept(stream)).await {
                Ok(Ok(tls)) => return (tls, remote),
                _ => continue,
            }
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        self.tcp.local_addr()
    }
}

/// Opens the listener when `MINIPLY_HOME_BIND` is set; the certificate lives
/// next to the database and is made on first start.
pub async fn listen(directory: &Path) -> Result<Option<Listener>, Box<dyn std::error::Error>> {
    let Ok(bind) = std::env::var("MINIPLY_HOME_BIND") else {
        return Ok(None);
    };
    let bind: SocketAddr = bind
        .parse()
        .map_err(|_| "MINIPLY_HOME_BIND must look like 0.0.0.0:8443")?;
    let address = match std::env::var("MINIPLY_HOME_ADDRESS") {
        Ok(given) => format!("https://{given}"),
        Err(_) => {
            let ip = if bind.ip().is_unspecified() {
                home_ip().ok_or(
                    "could not find the address in the home network; set MINIPLY_HOME_ADDRESS",
                )?
            } else {
                bind.ip()
            };
            match ip {
                IpAddr::V6(v6) => format!("https://[{v6}]:{}", bind.port()),
                IpAddr::V4(v4) => format!("https://{v4}:{}", bind.port()),
            }
        }
    };
    let (certificate, key) = certificate(directory, &address)?;
    let fingerprint = hex::encode(Sha256::digest(certificate.as_ref()));
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(vec![certificate], key)?;
    let tcp = TcpListener::bind(bind).await?;
    tracing::info!(%address, "home network shortcut ready");
    let _ = ROUTE.set(Route {
        address,
        fingerprint,
    });
    Ok(Some(Listener {
        tcp,
        tls: TlsAcceptor::from(Arc::new(config)),
    }))
}

/// The address this computer uses towards the internet, i.e. in the home
/// network. Connecting a UDP socket sends nothing; it only picks the route.
fn home_ip() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("1.1.1.1:53").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

/// The kept certificate, or a new one. Apps trust it by its fingerprint, so
/// names and dates in it only matter for readability.
fn certificate(
    directory: &Path,
    address: &str,
) -> Result<(CertificateDer<'static>, PrivateKeyDer<'static>), Box<dyn std::error::Error>> {
    let certificate_file = directory.join("home-certificate.pem");
    let key_file = directory.join("home-key.pem");
    if let (Ok(certificate), Ok(key)) = (std::fs::read(&certificate_file), std::fs::read(&key_file))
    {
        return Ok((
            CertificateDer::from_pem_slice(&certificate)?,
            PrivateKeyDer::from_pem_slice(&key)?,
        ));
    }
    let host = address
        .trim_start_matches("https://")
        .rsplit_once(':')
        .map_or(address, |(host, _)| host)
        .trim_matches(['[', ']'])
        .to_owned();
    let generated = rcgen::generate_simple_self_signed(vec![host, "mediaserver.local".into()])?;
    let certificate_pem = generated.cert.pem();
    let key_pem = generated.key_pair.serialize_pem();
    write_private(&key_file, key_pem.as_bytes())?;
    std::fs::write(&certificate_file, certificate_pem.as_bytes())?;
    Ok((
        CertificateDer::from_pem_slice(certificate_pem.as_bytes())?,
        PrivateKeyDer::from_pem_slice(key_pem.as_bytes())?,
    ))
}

fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(data)
    }
    #[cfg(not(unix))]
    std::fs::write(path, data)
}
