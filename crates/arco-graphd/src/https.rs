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
    service::{Result, Service},
    transport,
};

const IO_TIMEOUT: Duration = Duration::from_secs(4);
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(12);
const MAX_CONNECTIONS: usize = 32;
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
    let service = Arc::new(service);

    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(async move {
            let listener = TcpListener::bind(bind).await?;
            let addr = listener.local_addr()?;
            eprintln!("Arco Graph federation HTTPS listening on {addr}");
            let host_with_port = format!("{host}:{}", addr.port());
            let state = Arc::new(PeerService {
                service,
                host_with_port,
                default_host: (addr.port() == 443).then_some(host),
            });
            let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
            loop {
                let (socket, _) = listener.accept().await?;
                let Ok(slot) = Arc::clone(&slots).try_acquire_owned() else {
                    continue;
                };
                let tls = tls.clone();
                let state = Arc::clone(&state);
                tokio::spawn(async move {
                    let _slot = slot;
                    let Ok(Ok(stream)) = timeout(IO_TIMEOUT, tls.accept(socket)).await else {
                        return;
                    };
                    let handler = service_fn(move |request| {
                        let state = Arc::clone(&state);
                        async move { Ok::<_, Infallible>(handle(state, request).await) }
                    });
                    let connection = http1::Builder::new()
                        .timer(TokioTimer::new())
                        .header_read_timeout(IO_TIMEOUT)
                        .keep_alive(false)
                        .serve_connection(TokioIo::new(stream), handler);
                    let _ = timeout(CONNECTION_TIMEOUT, connection).await;
                });
            }
        })
}

struct PeerService {
    service: Arc<Service>,
    host_with_port: String,
    default_host: Option<String>,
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
        return refuse(request, StatusCode::FORBIDDEN).await;
    }
    if request.method() != Method::POST
        || request.uri().path_and_query().map(|p| p.as_str()) != Some("/rpc")
    {
        return refuse(request, StatusCode::NOT_FOUND).await;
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
        return refuse(request, StatusCode::UNAUTHORIZED).await;
    };

    let body = Limited::new(request.into_body(), transport::MAX_INPUT as usize);
    let data = match timeout(IO_TIMEOUT, body.collect()).await {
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

async fn refuse(request: Request<Incoming>, status: StatusCode) -> Response<Full<Bytes>> {
    let body = Limited::new(request.into_body(), REFUSED_BODY_LIMIT);
    let _ = timeout(IO_TIMEOUT, body.collect()).await;
    empty(status)
}

fn empty(status: StatusCode) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::default());
    *response.status_mut() = status;
    response
}
