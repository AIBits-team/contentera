//! Where backups are kept: a folder, or storage that speaks S3's protocol.

use std::{path::PathBuf, sync::Arc, time::Duration};

use async_trait::async_trait;
use http_body_util::BodyExt;
use object_store::{
    ClientOptions, ObjectStore,
    aws::AmazonS3Builder,
    client::{
        HttpClient, HttpConnector, HttpError, HttpErrorKind, HttpRequest, HttpResponse,
        HttpResponseBody, HttpService,
    },
    local::LocalFileSystem,
    path::Path,
    prefix::PrefixStore,
};

use super::{BackupError, Result};

const CONNECT_WAIT: Duration = Duration::from_secs(10);
/// How long the storage may send nothing.
const READ_WAIT: Duration = Duration::from_secs(60);

/// A bucket and how to sign in to it.
#[derive(Clone)]
pub struct S3 {
    pub bucket: String,
    /// The folder in the bucket; empty for the bucket itself.
    pub prefix: String,
    pub region: String,
    /// For storage that is not Amazon's, such as MinIO or Cloudflare R2.
    pub endpoint: Option<String>,
    pub access_key: String,
    pub secret_key: String,
}

impl std::fmt::Debug for S3 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "S3({}/{})", self.bucket, self.prefix)
    }
}

/// Opened storage.
#[derive(Clone)]
pub struct Place {
    pub store: Arc<dyn ObjectStore>,
    /// To remove what a stopped program left there, which the store does not
    /// show.
    pub(super) folder: Option<PathBuf>,
}

/// A folder on this machine. It must exist: a disk that is not mounted would
/// otherwise go unnoticed.
pub fn folder(path: &str) -> Result<Place> {
    let store = LocalFileSystem::new_with_prefix(path)
        .map_err(|e| BackupError::Setup(format!("the backup folder cannot be used: {e}")))?;
    // Remove the folder of a backup with its last file, and only report a
    // file as stored when it is on the disk.
    Ok(Place {
        store: Arc::new(store.with_automatic_cleanup(true).with_fsync(true)),
        folder: Some(path.into()),
    })
}

pub fn s3(place: &S3) -> Result<Place> {
    let setup = |e: &dyn std::fmt::Display| {
        BackupError::Setup(format!("the backup storage cannot be used: {e}"))
    };
    let mut builder = AmazonS3Builder::new()
        .with_bucket_name(&place.bucket)
        .with_region(&place.region)
        .with_access_key_id(&place.access_key)
        .with_secret_access_key(&place.secret_key)
        .with_http_connector(WebClient);
    if let Some(endpoint) = &place.endpoint {
        builder = builder
            .with_endpoint(endpoint.trim_end_matches('/'))
            // For storage in the same private network. The files are encrypted.
            .with_allow_http(endpoint.starts_with("http://"));
    }
    let store = builder.build().map_err(|e| setup(&e))?;
    let prefix = Path::parse(&place.prefix).map_err(|e| setup(&e))?;
    Ok(Place {
        store: Arc::new(PrefixStore::new(store, prefix)),
        folder: None,
    })
}

/// The web client the rest of the server uses. The one that comes with the
/// storage library would bring a second TLS stack.
#[derive(Debug)]
struct WebClient;

impl HttpConnector for WebClient {
    fn connect(&self, _: &ClientOptions) -> object_store::Result<HttpClient> {
        let client = reqwest::Client::builder()
            .connect_timeout(CONNECT_WAIT)
            .read_timeout(READ_WAIT)
            // A signed request is only valid for the address it was made for.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| object_store::Error::Generic {
                store: "S3",
                source: Box::new(e),
            })?;
        Ok(HttpClient::new(Requests(client)))
    }
}

#[derive(Debug)]
struct Requests(reqwest::Client);

#[async_trait]
impl HttpService for Requests {
    async fn call(&self, request: HttpRequest) -> Result<HttpResponse, HttpError> {
        let (head, body) = request.into_parts();
        let request = http::Request::from_parts(head, reqwest::Body::wrap(body));
        let request = request.try_into().map_err(failed)?;
        let response = self.0.execute(request).await.map_err(failed)?;
        let (head, body) = http::Response::<reqwest::Body>::from(response).into_parts();
        let body = HttpResponseBody::new(body.map_err(failed));
        Ok(HttpResponse::from_parts(head, body))
    }
}

/// The kind decides whether the library tries again.
fn failed(e: reqwest::Error) -> HttpError {
    let kind = if e.is_builder() {
        HttpErrorKind::InvalidRequest
    } else if e.is_connect() {
        HttpErrorKind::Connect
    } else if e.is_timeout() {
        HttpErrorKind::Timeout
    } else if e.is_decode() {
        HttpErrorKind::Decode
    } else {
        HttpErrorKind::Request
    };
    // The address holds nothing secret, but it is long and says little.
    HttpError::new(kind, e.without_url())
}
