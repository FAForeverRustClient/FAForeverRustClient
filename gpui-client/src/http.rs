//! The HTTP client GPUI loads remote pictures with (`img(url)`): avatars,
//! map, mod and replay previews, achievement icons, training thumbnails.
//!
//! Without one GPUI uses its null client and every remote picture shows its
//! fallback. This client is deliberately narrow: GET only, HTTPS only (also
//! after redirects), a timeout, a redirect limit and a size cap, so a picture
//! address in some catalogue cannot make the client fetch anything else or
//! hold an unbounded body in memory. It runs on a small Tokio runtime of its
//! own, apart from the core's.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use gpui_kit::http_client::http::HeaderValue;
use gpui_kit::http_client::{AsyncBody, HttpClient, Method, Request, Response, Url};

/// The largest picture accepted, in bytes.
const MAX_BYTES: usize = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_REDIRECTS: usize = 5;
const USER_AGENT: &str = concat!("faf-gpui/", env!("CARGO_PKG_VERSION"));

type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

pub struct ImageClient {
    client: reqwest::Client,
    runtime: tokio::runtime::Runtime,
    user_agent: HeaderValue,
}

impl ImageClient {
    pub fn new() -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .https_only(true)
            .timeout(TIMEOUT)
            .redirect(reqwest::redirect::Policy::limited(MAX_REDIRECTS))
            .build()?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("faf-gpui-images")
            .enable_all()
            .build()?;
        Ok(Self {
            client,
            runtime,
            user_agent: HeaderValue::from_static(USER_AGENT),
        })
    }
}

/// Why a request is refused before it is sent, if it is.
fn refusal(method: &Method, url: &str) -> Option<String> {
    if *method != Method::GET {
        return Some(format!("only GET is allowed, not {method}"));
    }
    match Url::parse(url) {
        Ok(parsed) if parsed.scheme() == "https" => None,
        Ok(parsed) => Some(format!("only https is allowed, not {}", parsed.scheme())),
        Err(error) => Some(format!("not an address: {error}")),
    }
}

/// Read a response body, refusing one larger than `MAX_BYTES`.
async fn read_capped(mut response: reqwest::Response) -> anyhow::Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BYTES as u64)
    {
        anyhow::bail!("picture larger than {MAX_BYTES} bytes");
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > MAX_BYTES {
            anyhow::bail!("picture larger than {MAX_BYTES} bytes");
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

impl HttpClient for ImageClient {
    fn user_agent(&self) -> Option<&HeaderValue> {
        Some(&self.user_agent)
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(&self, request: Request<AsyncBody>) -> BoxFuture<anyhow::Result<Response<AsyncBody>>> {
        let url = request.uri().to_string();
        if let Some(reason) = refusal(request.method(), &url) {
            return Box::pin(async move { Err(anyhow::anyhow!(reason)) });
        }
        let client = self.client.clone();
        let (reply, answer) = tokio::sync::oneshot::channel();
        self.runtime.spawn(async move {
            let result = async {
                let response = client.get(&url).send().await?;
                let status = response.status().as_u16();
                let content_type = response
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .cloned();
                let body = read_capped(response).await?;
                let mut builder = Response::builder().status(status);
                if let Some(value) = content_type.and_then(|v| v.to_str().ok().map(str::to_owned)) {
                    builder = builder.header("content-type", value);
                }
                Ok(builder.body(AsyncBody::from(body))?)
            }
            .await;
            let _ = reply.send(result);
        });
        Box::pin(async move {
            answer
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("picture request dropped")))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_get_is_sent() {
        assert_eq!(refusal(&Method::GET, "https://content.example/a.png"), None);
        assert!(refusal(&Method::GET, "http://content.example/a.png").is_some());
        assert!(refusal(&Method::GET, "file:///etc/passwd").is_some());
        assert!(refusal(&Method::POST, "https://content.example/a.png").is_some());
        assert!(refusal(&Method::GET, "not a url").is_some());
    }

    // Reaches the network: `cargo test -- --ignored fetches_a_public_picture`.
    #[test]
    #[ignore]
    fn fetches_a_public_picture() {
        let client = ImageClient::new().unwrap();
        let request =
            Request::get("https://content.faforever.com/maps/previews/small/scmp_009.png")
                .body(AsyncBody::empty())
                .unwrap();
        let response = block_on(client.send(request)).unwrap();
        assert!(
            response.status().is_success(),
            "status {}",
            response.status()
        );
        assert_eq!(
            response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
            Some("image/png")
        );
    }

    fn block_on<T>(future: BoxFuture<T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(future)
    }
}
