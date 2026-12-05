use suwayomi_source_api::{Http, Request, Response, SourceError};

pub struct HostHttp(reqwest::Client);

impl HostHttp {
    pub fn new(user_agent: &str) -> Result<Self, SourceError> {
        reqwest::Client::builder()
            .user_agent(user_agent)
            .cookie_store(true)
            .build()
            .map(Self)
            .map_err(|error| SourceError::Other(error.to_string()))
    }
}

#[async_trait::async_trait]
impl Http for HostHttp {
    async fn send(&self, request: Request) -> Result<Response, SourceError> {
        let method = reqwest::Method::from_bytes(request.method.as_bytes())
            .map_err(|error| SourceError::Other(error.to_string()))?;
        let mut builder = self.0.request(method, &request.url);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        if let Some(body) = request.body {
            builder = builder.body(body);
        }
        let response = builder.send().await.map_err(|error| SourceError::Io {
            host_unreachable: error.is_connect(),
        })?;
        let code = response.status().as_u16();
        let url = response.url().to_string();
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect();
        let body = response
            .bytes()
            .await
            .map_err(|_| SourceError::Io {
                host_unreachable: false,
            })?
            .to_vec();
        Ok(Response {
            code,
            url,
            headers,
            body,
        })
    }
}
