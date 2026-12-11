//! The HTTPS listener for federation peers: its configuration (`https` in the configuration
//! file), TLS, connection limits and timeouts. It serves only the calls the registry marks for
//! federation.
use std::{
    convert::Infallible,
    fs::File,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Method, Request, Response, StatusCode,
    body::{Bytes, Incoming},
    header,
    http::uri::Authority,
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use rustls::{
    ServerConfig,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use serde::Deserialize;
use tokio::{net::TcpListener, sync::Semaphore, time::timeout};
use tokio_rustls::TlsAcceptor;

use crate::{
    limits::check,
    service::{Result, Service},
    transport,
};

/// A refused request still has its body read, up to this size, before the reply: closing a socket with unread
/// bytes makes Windows reset the connection, and the client then sees an abort instead of the status code.
const REFUSED_BODY_LIMIT: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Listener {
    bind: SocketAddr,
    host: String,
    certificate: PathBuf,
    private_key: PathBuf,
    /// Time for the TLS handshake, the request headers and the body (100 ms–10 min, default 4 s).
    #[serde(default = "default_io_timeout")]
    io_timeout_ms: u64,
    /// Time for a whole connection (100 ms–1 h, default 12 s).
    #[serde(default = "default_connection_timeout")]
    connection_timeout_ms: u64,
    /// Connections served at once; more are closed on arrival (1–10000, default 32).
    #[serde(default = "default_max_connections")]
    max_connections: usize,
}

fn default_io_timeout() -> u64 {
    4_000
}

fn default_connection_timeout() -> u64 {
    12_000
}

fn default_max_connections() -> usize {
    32
}

impl Listener {
    pub(crate) fn resolve(&mut self, root: &Path) -> Result<()> {
        let host: Authority = self.host.parse()?;
        if host.as_str().contains('@') || host.port().is_some() {
            return Err(
                "HTTPS host must be a certificate name or IP address without a port".into(),
            );
        }
        self.certificate = root.join(&self.certificate);
        self.private_key = root.join(&self.private_key);
        check("https.io_timeout_ms", self.io_timeout_ms, 100, 600_000)?;
        check(
            "https.connection_timeout_ms",
            self.connection_timeout_ms,
            100,
            3_600_000,
        )?;
        check("https.max_connections", self.max_connections, 1, 10_000)?;
        Ok(())
    }

    fn tls(&self) -> Result<ServerConfig> {
        let certificates = CertificateDer::pem_file_iter(&self.certificate)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let file = File::open(&self.private_key)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err("HTTPS private key must be a regular file".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o077 != 0 {
                return Err("HTTPS private key must be private to its owner".into());
            }
        }
        let key = PrivateKeyDer::from_pem_reader(file)?;
        Ok(
            ServerConfig::builder_with_provider(rustls_pure::provider().into())
                .with_protocol_versions(&[&rustls::version::TLS13])?
                .with_no_client_auth()
                .with_single_cert(certificates, key)?,
        )
    }
}

pub(crate) fn serve(service: Service) -> Result<()> {
    let config = service.https_listener()?;
    let tls = TlsAcceptor::from(Arc::new(config.tls()?));
    let bind = config.bind;
    let host = config.host.clone();
    let io_timeout = Duration::from_millis(config.io_timeout_ms);
    let connection_timeout = Duration::from_millis(config.connection_timeout_ms);
    let max_connections = config.max_connections;
    let service = Arc::new(service);

    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(async move {
            let listener = TcpListener::bind(bind).await?;
            let addr = listener.local_addr()?;
            eprintln!("Arco Graph federation HTTPS listening on {addr}");
            tracing::info!(codice = "graph.ascolto", indirizzo = %addr, "federazione HTTPS in ascolto");
            let host_with_port = format!("{host}:{}", addr.port());
            let state = Arc::new(PeerService {
                service,
                host_with_port,
                default_host: (addr.port() == 443).then_some(host),
                io_timeout,
            });
            let slots = Arc::new(Semaphore::new(max_connections));
            loop {
                let (socket, _) = listener.accept().await?;
                let Ok(slot) = Arc::clone(&slots).try_acquire_owned() else {
                    continue;
                };
                let tls = tls.clone();
                let state = Arc::clone(&state);
                tokio::spawn(async move {
                    let _slot = slot;
                    let Ok(Ok(stream)) = timeout(io_timeout, tls.accept(socket)).await else {
                        return;
                    };
                    let handler = service_fn(move |request| {
                        let state = Arc::clone(&state);
                        async move { Ok::<_, Infallible>(handle(state, request).await) }
                    });
                    let connection = http1::Builder::new()
                        .timer(TokioTimer::new())
                        .header_read_timeout(io_timeout)
                        .keep_alive(false)
                        .serve_connection(TokioIo::new(stream), handler);
                    let _ = timeout(connection_timeout, connection).await;
                });
            }
        })
}

struct PeerService {
    service: Arc<Service>,
    host_with_port: String,
    default_host: Option<String>,
    io_timeout: Duration,
}

async fn handle(state: Arc<PeerService>, request: Request<Incoming>) -> Response<Full<Bytes>> {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok());
    if !host.is_some_and(|host| {
        host.eq_ignore_ascii_case(&state.host_with_port)
            || state
                .default_host
                .as_ref()
                .is_some_and(|name| host.eq_ignore_ascii_case(name))
    }) || request.headers().contains_key(header::ORIGIN)
    {
        return refuse(request, StatusCode::FORBIDDEN, state.io_timeout).await;
    }
    if request.method() != Method::POST
        || request.uri().path_and_query().map(|p| p.as_str()) != Some("/rpc")
    {
        return refuse(request, StatusCode::NOT_FOUND, state.io_timeout).await;
    }
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let Some(authorization) = token
        .filter(|token| state.service.authenticate(token).is_some())
        .map(str::to_owned)
    else {
        return refuse(request, StatusCode::UNAUTHORIZED, state.io_timeout).await;
    };

    let body = Limited::new(request.into_body(), transport::MAX_INPUT as usize);
    let data = match timeout(state.io_timeout, body.collect()).await {
        Ok(Ok(body)) => body.to_bytes(),
        Ok(Err(error)) if error.is::<http_body_util::LengthLimitError>() => {
            return empty(StatusCode::PAYLOAD_TOO_LARGE);
        }
        Ok(Err(_)) => return empty(StatusCode::BAD_REQUEST),
        Err(_) => return empty(StatusCode::REQUEST_TIMEOUT),
    };
    let result = tokio::task::spawn_blocking(move || {
        let session = state.service.authenticate(&authorization)?;
        transport::dispatch(&state.service, session, &data, None, true)
    })
    .await;
    match result {
        Ok(Some(reply)) => match serde_json::to_vec(&reply) {
            Ok(encoded) => {
                let mut response = Response::new(Full::new(Bytes::from(encoded)));
                response.headers_mut().insert(
                    header::CONTENT_TYPE,
                    hyper::header::HeaderValue::from_static("application/json"),
                );
                response
            }
            Err(_) => empty(StatusCode::INTERNAL_SERVER_ERROR),
        },
        Ok(None) => empty(StatusCode::NO_CONTENT),
        Err(_) => empty(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

async fn refuse(
    request: Request<Incoming>,
    status: StatusCode,
    io_timeout: Duration,
) -> Response<Full<Bytes>> {
    let body = Limited::new(request.into_body(), REFUSED_BODY_LIMIT);
    let _ = timeout(io_timeout, body.collect()).await;
    empty(status)
}

fn empty(status: StatusCode) -> Response<Full<Bytes>> {
    if status.is_client_error() || status.is_server_error() {
        tracing::warn!(
            codice = "graph.http-rifiuto",
            stato = status.as_u16(),
            "richiesta HTTPS rifiutata"
        );
    }
    let mut response = Response::new(Full::default());
    *response.status_mut() = status;
    response
}
