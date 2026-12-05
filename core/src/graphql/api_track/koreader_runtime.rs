use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use reqwest::{Client, Request};

use crate::config::ServerConfig;
use crate::koreader::http::{HttpResponse, ReqwestTransport, Transport, TransportError};

#[async_trait]
pub trait DynTransport: Send + Sync {
    async fn send(&self, request: Request) -> Result<HttpResponse, TransportError>;
}

pub struct ReqwestDynTransport {
    inner: ReqwestTransport,
}

impl ReqwestDynTransport {
    #[must_use]
    pub fn new(client: Client) -> Self {
        Self {
            inner: ReqwestTransport::new(client),
        }
    }
}

#[async_trait]
impl DynTransport for ReqwestDynTransport {
    async fn send(&self, request: Request) -> Result<HttpResponse, TransportError> {
        self.inner.send(request).await
    }
}

pub(crate) struct DynTransportAdapter(pub Arc<dyn DynTransport>);

impl Transport for DynTransportAdapter {
    fn send(
        &self,
        request: Request,
    ) -> impl Future<Output = Result<HttpResponse, TransportError>> + Send {
        let inner = Arc::clone(&self.0);
        async move { inner.send(request).await }
    }
}

pub struct KoreaderSyncRuntime {
    pub config: ServerConfig,
    pub transport: Arc<dyn DynTransport>,
    pub downloads_root: PathBuf,
    pub os_name: String,
}

impl KoreaderSyncRuntime {
    #[must_use]
    pub fn new(
        config: ServerConfig,
        transport: Arc<dyn DynTransport>,
        downloads_root: PathBuf,
        os_name: impl Into<String>,
    ) -> Self {
        Self {
            config,
            transport,
            downloads_root,
            os_name: os_name.into(),
        }
    }
}
