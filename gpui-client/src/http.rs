//! The HTTP client GPUI loads remote pictures with (`img(url)`): avatars,
//! map, mod and replay previews, achievement icons, training thumbnails.
//!
//! Without one GPUI uses its null client and every remote picture shows its
//! fallback. This client is deliberately narrow: GET only, HTTPS only (also
//! after redirects), a timeout, a redirect limit and a size cap, so a picture
//! address in some catalogue cannot make the client fetch anything else or
//! hold an unbounded body in memory. What comes back has to be a picture of a
//! known format and a bounded size ([`guard`]). It runs on a small Tokio runtime of its
//! own, apart from the core's.
//!
//! Pictures share a limited number of download slots, so a long grid cannot
//! open hundreds of connections at once. Requests marked [`Unqueued`], such as
//! the news hub's feed, skip those slots and never wait behind pictures.

pub(crate) mod disk;
mod guard;
pub(crate) mod pictures;
mod scheduler;
pub(crate) use scheduler::Scheduler;

use disk::{DiskCache, Lookup};

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::http_client::http::HeaderValue;
use gpui_kit::http_client::{AsyncBody, HttpClient, Method, Request, Response, Url};

/// The largest picture accepted, in bytes.
const MAX_BYTES: usize = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_REDIRECTS: usize = 5;
const USER_AGENT: &str = concat!("faf-gpui/", env!("CARGO_PKG_VERSION"));
/// Picture downloads running at once: enough to fill a vault page quickly,
/// few enough that scrolling through a long grid stays a queue.
const PICTURE_SLOTS: usize = 16;

/// A request extension, never sent to the server, for a request that must
/// not wait behind queued pictures.
#[derive(Clone, Copy, Debug)]
pub struct Unqueued;

type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

pub struct ImageClient {
    /// Built lazily off the async worker on the first actual network download,
    /// so startup never blocks on TLS/root-certificate setup before the main
    /// window opens, concurrent disk-cache lookups never stall behind it, and
    /// transient init errors are not cached forever.
    client: Arc<tokio::sync::OnceCell<reqwest::Client>>,
    cache: Option<DiskCache>,
    pub(crate) scheduler: Scheduler,
    runtime: tokio::runtime::Runtime,
    user_agent: HeaderValue,
}

impl ImageClient {
    pub fn new(cache: Option<DiskCache>) -> anyhow::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("faf-gpui-images")
            .enable_all()
            .build()?;
        Ok(Self {
            client: Arc::new(tokio::sync::OnceCell::new()),
            cache,
            scheduler: Scheduler::new(Arc::new(tokio::sync::Semaphore::new(PICTURE_SLOTS))),
            runtime,
            user_agent: HeaderValue::from_static(USER_AGENT),
        })
    }
}

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .https_only(true)
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::limited(MAX_REDIRECTS))
        .build()
        .map_err(|error| error.to_string())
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

// Do not persist signed URLs, credentials or per-user request variants.
fn public_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
}

fn picture_response(
    status: u16,
    content_type: Option<&str>,
    body: Vec<u8>,
) -> anyhow::Result<Response<AsyncBody>> {
    let mut builder = Response::builder().status(status);
    if let Some(value) = content_type {
        builder = builder.header("content-type", value);
    }
    Ok(builder.body(AsyncBody::from(body))?)
}

impl HttpClient for ImageClient {
    fn user_agent(&self) -> Option<&HeaderValue> {
        Some(&self.user_agent)
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(&self, request: Request<AsyncBody>) -> BoxFuture<anyhow::Result<Response<AsyncBody>>> {
        let named = request.uri().to_string();
        if let Some(reason) = refusal(request.method(), &named) {
            return Box::pin(async move { Err(anyhow::anyhow!(reason)) });
        }
        // Here and not where a picture is named: its name is also its key.
        let url = faf_app::infra::region::regional(&named).into_owned();
        let client = self.client.clone();
        let downloads = request
            .extensions()
            .get::<Unqueued>()
            .is_none()
            .then(|| self.scheduler.clone());
        let cache = self
            .cache
            .as_ref()
            .filter(|_| {
                downloads.is_some()
                    && request
                        .headers()
                        .keys()
                        .all(|name| matches!(name.as_str(), "user-agent" | "accept-encoding"))
                    && Url::parse(&url).is_ok_and(|url| public_url(&url))
            })
            .cloned();
        let (mut reply, answer) = tokio::sync::oneshot::channel();
        self.runtime.spawn(async move {
            let download = async {
                let pending = if let (Some(cache), Some(queue)) = (&cache, &downloads) {
                    match cache.lookup(&url).await {
                        Some(Lookup::Hit(body, mime)) => {
                            queue.disk_result(true);
                            // It may have been saved before this was checked.
                            let body = match guard::checked(body).await {
                                Ok(body) => body,
                                Err(error) => {
                                    cache.invalidate(&url);
                                    return Err(error);
                                }
                            };
                            return picture_response(200, Some(mime), body);
                        }
                        Some(Lookup::Miss(miss)) => {
                            queue.disk_result(false);
                            Some((cache, miss))
                        }
                        None => None,
                    }
                } else {
                    None
                };
                // Queue before the request timeout starts, which reqwest
                // counts from `send`. By its name, which is how the queue
                // knows the visible pictures.
                let _permit = match &downloads {
                    Some(queue) => Some(queue.acquire(&named).await?),
                    None => None,
                };
                let client = client
                    .get_or_try_init(|| async {
                        tokio::task::spawn_blocking(build_http_client)
                            .await
                            .map_err(|error| anyhow::anyhow!("{error}"))?
                            .map_err(|error| anyhow::anyhow!("{error}"))
                    })
                    .await?
                    .clone();
                let response = client.get(&url).send().await?;
                let status = response.status().as_u16();
                let content_type = response
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .cloned();
                let save = pending.and_then(|(cache, miss)| {
                    if status != 200 || !public_url(response.url()) {
                        return None;
                    }
                    // A mutable URL can redirect to a pinned file today and a
                    // different revision tomorrow. Classify the original key.
                    let original = Url::parse(&url).ok()?;
                    let expires = disk::expiry(response.headers(), &original, disk::now())?;
                    Some((cache, miss, expires))
                });
                let mut body = read_capped(response).await?;
                // Not the news feed, which is no picture, nor the text of an
                // error, which is never decoded.
                if downloads.is_some() && (200..300).contains(&status) {
                    body = guard::checked(body).await?;
                }
                if let Some((cache, miss, expires)) = save {
                    cache.save(miss, expires, &body);
                }
                picture_response(
                    status,
                    content_type.as_ref().and_then(|v| v.to_str().ok()),
                    body,
                )
            };
            // Stop once nobody waits: a news reload or a closed view drops
            // its task. Pictures still loading stay in the picture cache, so
            // their downloads run to the end.
            tokio::select! {
                biased;
                _ = reply.closed() => (),
                result = download => { let _ = reply.send(result); }
            }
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

    #[test]
    fn unqueued_requests_skip_busy_picture_slots() {
        let client = ImageClient::new(None).unwrap();
        // A closed local port: both requests fail fast once they are sent.
        let request = |unqueued: bool| {
            let builder = Request::get("https://127.0.0.1:9/");
            let builder = if unqueued {
                builder.extension(Unqueued)
            } else {
                builder
            };
            builder.body(AsyncBody::empty()).unwrap()
        };
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let _busy = client
                    .scheduler
                    .slots
                    .clone()
                    .acquire_many_owned(PICTURE_SLOTS as u32)
                    .await
                    .unwrap();
                let answered = |wait, request| tokio::time::timeout(wait, client.send(request));
                assert!(
                    answered(Duration::from_secs(10), request(true))
                        .await
                        .is_ok(),
                    "an unqueued request is sent at once"
                );
                assert!(
                    answered(Duration::from_millis(500), request(false))
                        .await
                        .is_err(),
                    "a picture waits for a free slot"
                );
            });
    }

    // Reaches the network: `cargo test -- --ignored fetches_a_public_picture`.
    #[test]
    #[ignore]
    fn fetches_a_public_picture() {
        let client = ImageClient::new(None).unwrap();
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

    // Reaches the network: `cargo test -- --ignored refuses_a_public_svg`.
    #[test]
    #[ignore]
    fn refuses_a_public_svg() {
        let client = ImageClient::new(None).unwrap();
        let request = Request::get("https://www.faforever.com/images/logos/discord.svg")
            .body(AsyncBody::empty())
            .unwrap();
        let refused = block_on(client.send(request)).err().unwrap();
        assert!(refused.to_string().contains("format"), "{refused}");
    }

    fn block_on<T>(future: BoxFuture<T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(future)
    }
}
