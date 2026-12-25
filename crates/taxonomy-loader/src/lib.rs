//! XBRL taxonomy loader.
//!
//! Loads dimension taxonomies from XSD schema files and definition linkbases.
//!
//! Follows schema imports and includes, definition linkbases (referenced or
//! embedded in a schema) and the schemas that definition locators point to; a
//! missing one is an error. Label, presentation, calculation and reference
//! linkbases, and `roleRef`/`arcroleRef` targets, are neither loaded nor
//! checked.
//!
//! # Example
//!
//! ```
//! use xbrlkit_taxonomy_loader::load_taxonomy;
//!
//! // Load from an entrypoint URL or local path
//! // let taxonomy = load_taxonomy("https://xbrl.fasb.org/us-gaap/2024/entire/us-gaap-2024.xsd")?;
//! ```

mod error;
mod linkbase;
mod schema;
mod xml_util;

pub use error::TaxonomyLoaderError;

// Re-export taxonomy_dimensions types for CLI and other consumers
pub use xbrlkit_taxonomy_types::DimensionTaxonomy;
pub use xbrlkit_taxonomy_types::{Dimension, Domain, Hypercube};

use schema::NamespaceRule;
use sha2::{Digest as _, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::net::ToSocketAddrs;
use std::path::Path;
use std::time::Duration;

/// Default timeout for HTTP requests (30 seconds).
#[cfg(feature = "http")]
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum taxonomy document size accepted from a remote host (10 MiB).
#[cfg(feature = "http")]
const MAX_REMOTE_BYTES: usize = 10 * 1024 * 1024;

/// Maximum HTTP redirects followed for a taxonomy fetch.
#[cfg(feature = "http")]
const MAX_REDIRECTS: usize = 5;

/// Returns true for loopback, private, link-local, CGNAT, reserved, or
/// unspecified IPs, including IPv4-mapped IPv6 addresses.
///
/// This is a denylist of non-public ranges: anything not matched here is
/// treated as public and routable. The leftover deprecated/transition ranges
/// (`fec0::/10`, 6to4/Teredo embeddings) are unrouted on normal stacks and
/// documented as residual rather than enumerated.
fn is_non_public_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || o[0] == 0 // 0.0.0.0/8 ("this network"; only 0.0.0.0 is a valid use)
                || (o[0] == 100 && (64..=127).contains(&o[1])) // CGNAT 100.64/10
                || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0/24
                || (o[0] == 192 && o[1] == 0 && o[2] == 2) // TEST-NET-1 192.0.2/24
                || (o[0] == 198 && o[1] == 51 && o[2] == 100) // TEST-NET-2 198.51.100/24
                || (o[0] == 203 && o[1] == 0 && o[2] == 113) // TEST-NET-3 203.0.113/24
                || (o[0] == 198 && (18..=19).contains(&o[1])) // benchmarking 198.18/15
                || o[0] >= 240 // reserved 240/4
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_non_public_ip(std::net::IpAddr::V4(v4));
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xffc0) == 0xfec0 // site-local fec0::/10 (deprecated)
                || (v6.segments()[0] == 0x2001 && v6.segments()[1] == 0x0db8) // documentation 2001:db8::/32
        }
    }
}

/// DNS resolver that only ever yields public IP addresses.
///
/// This is the connect-time enforcement behind the SSRF guard. The
/// pre-flight `validate_remote_url` check and the actual connection setup are
/// otherwise two independent DNS resolutions, so a hostile domain could pass
/// validation with public records and then rebind to a private address at
/// connect time (DNS rebinding / TTL-0 flux). Resolving *through* this
/// resolver closes that window: a private address can never be handed to the
/// connector, no matter when the records change. Resolution failure (or zero
/// public addresses) fails closed.
#[cfg(feature = "http")]
#[derive(Debug, Default)]
struct PublicOnlyResolver;

#[cfg(feature = "http")]
impl reqwest::dns::Resolve for PublicOnlyResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let to_error = |message: String| -> Box<dyn std::error::Error + Send + Sync> {
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    message,
                ))
            };
            // Resolution runs on the shared bounded resolver service, never on
            // the async runtime thread, and the caller stops waiting after the
            // deadline. `getaddrinfo` itself is not cancellable, so the worker
            // may finish later; the service bounds concurrent workers and
            // queued work, and the deadline bounds how long a fetch can be
            // held. Timeout and saturation fail the lookup closed.
            let addrs = resolve_async(&host, 0, DNS_RESOLVE_TIMEOUT)
                .await
                .map_err(|e| {
                    let message = if e.kind() == std::io::ErrorKind::TimedOut {
                        e.to_string()
                    } else {
                        format!("taxonomy DNS resolution failed for {host}: {e}")
                    };
                    to_error(message)
                })?;

            let public: Vec<std::net::SocketAddr> = addrs
                .into_iter()
                .filter(|addr| !is_non_public_ip(addr.ip()))
                .collect();
            if public.is_empty() {
                return Err(to_error(format!(
                    "taxonomy host {host} resolves only to non-public addresses"
                )));
            }
            let addrs: reqwest::dns::Addrs = Box::new(public.into_iter());
            Ok(addrs)
        })
    }
}

/// Upper bound for any single DNS resolution performed by the loader.
const DNS_RESOLVE_TIMEOUT: Duration = Duration::from_secs(5);
/// Fixed resolver worker count; lookups beyond this queue up rather than
/// spawning unbounded threads when DNS stalls.
const DNS_WORKERS: usize = 2;
const DNS_QUEUE: usize = 32;

type ResolveOutcome = std::io::Result<Vec<std::net::SocketAddr>>;

enum ResolveResponder {
    Sync(std::sync::mpsc::Sender<ResolveOutcome>),
    #[cfg_attr(not(feature = "http"), allow(dead_code))]
    Async(tokio::sync::oneshot::Sender<ResolveOutcome>),
}

struct ResolveJob {
    host: String,
    port: u16,
    responder: ResolveResponder,
}

#[cfg(test)]
type TestResolverFn = dyn Fn(&str, u16) -> ResolveOutcome + Send + Sync;

#[cfg(test)]
static TEST_RESOLVER: std::sync::Mutex<Option<std::sync::Arc<TestResolverFn>>> =
    std::sync::Mutex::new(None);

fn resolve_host(host: &str, port: u16) -> ResolveOutcome {
    #[cfg(test)]
    {
        let resolver = TEST_RESOLVER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(resolver) = resolver {
            return resolver(host, port);
        }
    }
    (host, port)
        .to_socket_addrs()
        .map(Iterator::collect::<Vec<_>>)
}

/// Bounded resolver service shared by the synchronous preflight and the
/// connect-time HTTP resolver across the whole process.
///
/// A stalled `getaddrinfo` cannot be cancelled portably, so the bound is on
/// worker lifetime and queued work: two long-lived workers, a bounded queue,
/// and a caller deadline. Once the queue is full, new lookups fail closed
/// instead of accumulating threads.
fn dns_pool() -> &'static std::sync::mpsc::SyncSender<ResolveJob> {
    use std::sync::{Arc, Mutex, OnceLock};
    static POOL: OnceLock<std::sync::mpsc::SyncSender<ResolveJob>> = OnceLock::new();
    POOL.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<ResolveJob>(DNS_QUEUE);
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..DNS_WORKERS {
            let rx = Arc::clone(&rx);
            std::thread::spawn(move || {
                loop {
                    let job = {
                        let guard = rx.lock().expect("dns queue mutex");
                        guard.recv()
                    };
                    let Ok(ResolveJob {
                        host,
                        port,
                        responder,
                    }) = job
                    else {
                        return;
                    };
                    let outcome = resolve_host(&host, port);
                    match responder {
                        ResolveResponder::Sync(tx) => {
                            let _ = tx.send(outcome);
                        }
                        ResolveResponder::Async(tx) => {
                            let _ = tx.send(outcome);
                        }
                    }
                }
            });
        }
        tx
    })
}

fn submit(host: &str, port: u16, responder: ResolveResponder) -> bool {
    dns_pool()
        .try_send(ResolveJob {
            host: host.to_owned(),
            port,
            responder,
        })
        .is_ok()
}

fn resolve_blocking(host: &str, port: u16, timeout: Duration) -> Option<ResolveOutcome> {
    let (tx, rx) = std::sync::mpsc::channel();
    if !submit(host, port, ResolveResponder::Sync(tx)) {
        return None;
    }
    rx.recv_timeout(timeout).ok()
}

#[cfg_attr(not(feature = "http"), allow(dead_code))]
async fn resolve_async(host: &str, port: u16, timeout: Duration) -> ResolveOutcome {
    let (tx, rx) = tokio::sync::oneshot::channel();
    if !submit(host, port, ResolveResponder::Async(tx)) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            format!("taxonomy DNS resolver queue is full for {host}"),
        ));
    }
    match tokio::time::timeout(timeout, rx).await {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(_)) => Err(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            format!("taxonomy DNS resolver dropped job for {host}"),
        )),
        Err(_) => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("taxonomy DNS resolution timed out for {host}"),
        )),
    }
}

/// Runs blocking work on a helper thread and gives up after `timeout`.
/// Retained for deadline regression tests.
#[cfg(test)]
fn run_with_deadline<T: Send + 'static>(
    timeout: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    rx.recv_timeout(timeout).ok()
}

/// Returns true when DNS resolves `host` to any non-public address.
///
/// Fail closed: resolution error, timeout and queue saturation are all treated
/// as rejections, so a fetch never proceeds without a completed address check.
fn resolves_to_non_public(host: &str, port: u16) -> bool {
    match resolve_blocking(host, port, DNS_RESOLVE_TIMEOUT) {
        Some(Ok(addrs)) => addrs.iter().any(|addr| is_non_public_ip(addr.ip())),
        Some(Err(_)) | None => true,
    }
}

/// Validates a remote taxonomy URL before any network I/O (SSRF guard).
///
/// Only `http`/`https` without credentials are allowed. Literal private or
/// loopback IPs, `localhost`, and (when configured) hosts outside the
/// `XBRLKIT_TAXONOMY_ALLOWED_HOSTS` allowlist are rejected without DNS. The
/// stage that performs DNS is [`validate_remote_url_dns`].
fn validate_remote_url(url: &url::Url) -> Result<(), TaxonomyLoaderError> {
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err(TaxonomyLoaderError::UnsupportedUrl(redacted_url(url)));
    }
    if !url.username().is_empty() || url.password().is_some() {
        // Never echo credentials back in an error message.
        return Err(TaxonomyLoaderError::UnsupportedUrl(redacted_url(url)));
    }
    // Use the parsed host (not host_str) so bracketed IPv6 literals such as
    // [::1] are classified as IPs instead of silently skipping the check.
    // A single trailing dot is stripped so `localhost.` cannot evade it.
    let host_owned: std::net::IpAddr;
    let host: &str = match url.host() {
        Some(url::Host::Ipv4(v4)) => {
            host_owned = std::net::IpAddr::V4(v4);
            if is_non_public_ip(host_owned) {
                return Err(TaxonomyLoaderError::UnsupportedUrl(redacted_url(url)));
            }
            return validate_allowlist(url, &v4.to_string());
        }
        Some(url::Host::Ipv6(v6)) => {
            host_owned = std::net::IpAddr::V6(v6);
            if is_non_public_ip(host_owned) {
                return Err(TaxonomyLoaderError::UnsupportedUrl(redacted_url(url)));
            }
            return validate_allowlist(url, &v6.to_string());
        }
        Some(url::Host::Domain(domain)) => domain.trim_end_matches('.'),
        None => return Err(TaxonomyLoaderError::UnsupportedUrl(redacted_url(url))),
    };
    if host.eq_ignore_ascii_case("localhost")
        || host
            .rsplit('.')
            .next()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("local"))
    {
        return Err(TaxonomyLoaderError::UnsupportedUrl(redacted_url(url)));
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>()
        && is_non_public_ip(ip)
    {
        return Err(TaxonomyLoaderError::UnsupportedUrl(redacted_url(url)));
    }
    // Allowlist first: a disallowed host must never trigger resolution.
    validate_allowlist(url, host)
}

/// DNS pre-flight guard: reject names that currently resolve privately.
///
/// This is fail-fast defense in depth, not the enforcement point: the HTTP
/// client resolves through `PublicOnlyResolver`, which re-validates at connect
/// time and can never hand a private address to the connector (closes the
/// validation-vs-connect rebinding window). Resolution failure here is not a
/// rejection; the client surfaces it. This stage performs network I/O, so it
/// runs only on the actual fetch path — never on a cache hit.
fn validate_remote_url_dns(url: &url::Url) -> Result<(), TaxonomyLoaderError> {
    let Some(host) = url.host_str() else {
        return Err(TaxonomyLoaderError::UnsupportedUrl(redacted_url(url)));
    };
    let host = host
        .trim_end_matches('.')
        .trim_start_matches('[')
        .trim_end_matches(']');
    let port = url.port_or_known_default().unwrap_or(443);
    if resolves_to_non_public(host, port) {
        return Err(TaxonomyLoaderError::UnsupportedUrl(redacted_url(url)));
    }
    Ok(())
}

/// URL text safe for error messages and logs: credentials and query/fragment
/// removed so secrets cannot leak through diagnostics.
fn redacted_url(url: &url::Url) -> String {
    let mut sanitized = url.clone();
    if sanitized.set_username("").is_err() || sanitized.set_password(None).is_err() {
        return "<invalid url>".to_string();
    }
    sanitized.set_query(None);
    sanitized.set_fragment(None);
    sanitized.to_string()
}

/// Scrubs the raw URL from a diagnostic, replacing it with its redacted form.
fn scrub_url_from_message(message: &str, raw_url: &str) -> String {
    let safe_url = raw_url.parse::<url::Url>().map_or_else(
        |_| "<invalid url>".to_string(),
        |parsed| redacted_url(&parsed),
    );
    message.replace(raw_url, &safe_url)
}

fn validate_allowlist(url: &url::Url, host: &str) -> Result<(), TaxonomyLoaderError> {
    let configured = std::env::var("XBRLKIT_TAXONOMY_ALLOWED_HOSTS").ok();
    validate_allowlist_value(url, host, configured.as_deref())
}

/// Pure allowlist check so tests do not mutate process-wide environment state.
fn validate_allowlist_value(
    url: &url::Url,
    host: &str,
    configured: Option<&str>,
) -> Result<(), TaxonomyLoaderError> {
    if let Some(allowlist) = configured {
        let allowed: Vec<String> = allowlist
            .split(',')
            .map(|h| h.trim().to_ascii_lowercase())
            .filter(|h| !h.is_empty())
            .collect();
        if !allowed.is_empty() && !allowed.iter().any(|h| h == &host.to_ascii_lowercase()) {
            return Err(TaxonomyLoaderError::UnsupportedUrl(redacted_url(url)));
        }
    }
    Ok(())
}

/// Response data needed by the loader, kept independent of the HTTP client
/// implementation so tests can exercise remote-loading branches without
/// opening a network connection.
#[derive(Debug, Clone)]
struct HttpResponse {
    status: u16,
    status_text: String,
    body: Vec<u8>,
}

impl HttpResponse {
    fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

trait HttpTransport: std::fmt::Debug + Send + Sync {
    fn fetch(&self, url: &str) -> Result<HttpResponse, String>;
}

#[cfg(feature = "http")]
#[derive(Debug, Clone)]
struct ReqwestTransport {
    client: reqwest::blocking::Client,
}

#[cfg(feature = "http")]
impl HttpTransport for ReqwestTransport {
    fn fetch(&self, url: &str) -> Result<HttpResponse, String> {
        let response = self
            .client
            .get(url)
            .send()
            .map_err(|e| scrub_url_from_message(&e.without_url().to_string(), url))?;
        let status = response.status();
        let status_text = status.to_string();
        let status_code = status.as_u16();
        // Success bodies stream through the same byte budget as before
        // (fast content-length rejection, then capped transfer);
        // error bodies are discarded.
        let body = if status.is_success() {
            if let Some(len) = response.content_length()
                && len > MAX_REMOTE_BYTES as u64
            {
                return Err(format!("response exceeds {MAX_REMOTE_BYTES} byte limit"));
            }
            let bytes = TaxonomyLoader::read_capped_body(response, url, MAX_REMOTE_BYTES)
                .map_err(|e| e.to_string())?;
            String::from_utf8(bytes)
                .map_err(|e| format!("invalid UTF-8: {e}"))?
                .into_bytes()
        } else {
            Vec::new()
        };
        Ok(HttpResponse {
            status: status_code,
            status_text,
            body,
        })
    }
}

/// Loads a dimension taxonomy from an entrypoint URL or local path.
///
/// # Errors
///
/// Returns an error if the taxonomy cannot be loaded or parsed.
pub fn load_taxonomy(entrypoint: &str) -> Result<DimensionTaxonomy, TaxonomyLoaderError> {
    let loader = TaxonomyLoader::new();
    loader.load(entrypoint)
}

/// XBRL taxonomy loader with optional caching support.
#[derive(Debug, Clone)]
pub struct TaxonomyLoader {
    cache_dir: Option<std::path::PathBuf>,
    /// Path to the `targetNamespace` of each schema and the target namespaces it
    /// was read under. A schema without one has that of each including schema.
    visited: std::cell::RefCell<HashMap<String, (String, HashSet<String>)>>,
    cache_hits: std::cell::RefCell<HashSet<String>>,
    loaded_schemas: std::cell::RefCell<HashSet<String>>,
    offline_contents: Option<HashMap<String, String>>,
    http_transport: Option<std::sync::Arc<dyn HttpTransport>>,
    /// Runtime network policy: when true, URL fetches fail instead of
    /// opening a socket (cache and offline content still resolve).
    offline: bool,
    /// Declarations by document and element `id`, built while parsing schemas so
    /// linkbase locators resolve by schema element identity rather than document
    /// prefixes.
    schema_index: std::cell::RefCell<schema::SchemaIndex>,
    /// Location to hexadecimal SHA-256 of each document of the last load.
    document_digests: std::cell::RefCell<BTreeMap<String, String>>,
}

impl Default for TaxonomyLoader {
    fn default() -> Self {
        Self::new()
    }
}

impl TaxonomyLoader {
    /// Creates a new taxonomy loader without caching.
    #[must_use]
    pub fn new() -> Self {
        Self {
            cache_dir: None,
            visited: std::cell::RefCell::new(HashMap::new()),
            cache_hits: std::cell::RefCell::new(HashSet::new()),
            loaded_schemas: std::cell::RefCell::new(HashSet::new()),
            offline_contents: None,
            http_transport: None,
            offline: false,
            schema_index: std::cell::RefCell::default(),
            document_digests: std::cell::RefCell::default(),
        }
    }

    /// Creates a new taxonomy loader with a cache directory.
    #[must_use]
    pub fn with_cache_dir(path: impl Into<std::path::PathBuf>) -> Self {
        Self::with_cache_dir_and_offline_contents(path.into(), None)
    }

    /// Creates a loader with a cache and deterministic content for one URL.
    ///
    /// The configured content is used only after a cache miss and is written
    /// to the cache. This provides an offline seam for acceptance tests while
    /// preserving the normal HTTP path for other URLs.
    #[must_use]
    pub fn with_cache_dir_and_offline_content(
        path: impl Into<std::path::PathBuf>,
        url: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        let mut offline_contents = HashMap::new();
        offline_contents.insert(url.into(), content.into());
        Self::with_cache_dir_and_offline_contents(path.into(), Some(offline_contents))
    }

    fn with_cache_dir_and_offline_contents(
        cache_dir: std::path::PathBuf,
        offline_contents: Option<HashMap<String, String>>,
    ) -> Self {
        let http_transport = Self::build_http_transport();
        Self {
            cache_dir: Some(cache_dir),
            visited: std::cell::RefCell::new(HashMap::new()),
            cache_hits: std::cell::RefCell::new(HashSet::new()),
            loaded_schemas: std::cell::RefCell::new(HashSet::new()),
            offline_contents,
            http_transport,
            offline: false,
            schema_index: std::cell::RefCell::default(),
            document_digests: std::cell::RefCell::default(),
        }
    }

    /// Creates a loader that never opens a network connection.
    ///
    /// Local paths, the cache and deterministic offline content still resolve;
    /// any other URL fails with an explicit offline-policy error.
    #[must_use]
    pub fn offline() -> Self {
        Self {
            offline: true,
            http_transport: None,
            ..Self::new()
        }
    }

    /// Creates a loader that never opens a network connection and resolves
    /// remote documents only from `path`.
    ///
    /// This is the acceptance shape: a pinned cache plus the offline policy,
    /// so a run cannot silently depend on the network.
    #[must_use]
    pub fn offline_with_cache_dir(path: impl Into<std::path::PathBuf>) -> Self {
        Self {
            offline: true,
            http_transport: None,
            ..Self::with_cache_dir(path)
        }
    }

    /// Returns the URLs served from the local cache by this loader.
    #[must_use]
    pub fn cache_hits(&self) -> HashSet<String> {
        self.cache_hits.borrow().clone()
    }

    /// Returns the schemas successfully resolved by this loader.
    #[must_use]
    pub fn loaded_schemas(&self) -> HashSet<String> {
        self.loaded_schemas.borrow().clone()
    }

    /// Returns a SHA-256 that identifies the content of the documents read by
    /// the last load, from the cache or elsewhere.
    ///
    /// It is computed over the distinct hexadecimal SHA-256 digests of the
    /// documents, sorted, each followed by a newline. Locations do not count,
    /// so the same taxonomy has the same digest in every directory.
    #[must_use]
    pub fn dts_digest(&self) -> String {
        let digests = self.document_digests.borrow();
        let mut hasher = Sha256::new();
        for digest in digests.values().collect::<BTreeSet<_>>() {
            hasher.update(digest);
            hasher.update("\n");
        }
        format!("{:x}", hasher.finalize())
    }

    /// Builds the HTTP transport with proper configuration.
    #[cfg(feature = "http")]
    fn build_http_transport() -> Option<std::sync::Arc<dyn HttpTransport>> {
        reqwest::blocking::Client::builder()
            .timeout(HTTP_TIMEOUT)
            // Connect-time SSRF enforcement: every connection the client
            // makes resolves through `PublicOnlyResolver`, so private or
            // loopback addresses are unreachable even if DNS records change
            // after the pre-flight check (rebinding / TTL-0 flux).
            .dns_resolver(std::sync::Arc::new(PublicOnlyResolver))
            // Ambient proxy configuration (`HTTP_PROXY`/`HTTPS_PROXY`) would
            // move name resolution and connection setup to a third party the
            // IP checks cannot see. Taxonomy fetches bypass proxies so the
            // validated address is the connected address.
            .no_proxy()
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                // Re-validate every redirect target so a public URL cannot
                // bounce the fetch to a private or loopback host.
                if attempt.previous().len() > MAX_REDIRECTS {
                    attempt.error("too many redirects")
                } else if validate_remote_url(attempt.url()).is_ok() {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .user_agent(concat!("xbrlkit/", env!("CARGO_PKG_VERSION")))
            .build()
            .ok()
            .map(|client| {
                std::sync::Arc::new(ReqwestTransport { client })
                    as std::sync::Arc<dyn HttpTransport>
            })
    }

    /// Builds no transport when the http feature is disabled.
    #[cfg(not(feature = "http"))]
    fn build_http_transport() -> Option<std::sync::Arc<dyn HttpTransport>> {
        None
    }

    /// Loads a dimension taxonomy from an entrypoint.
    ///
    /// # Errors
    ///
    /// Returns an error if the taxonomy cannot be loaded or parsed.
    pub fn load(&self, entrypoint: &str) -> Result<DimensionTaxonomy, TaxonomyLoaderError> {
        // `visited` and the schema index belong to one resolution pass; a
        // loader can be reused for a later load and should resolve the
        // entrypoint and schema identities fresh.
        self.visited.borrow_mut().clear();
        *self.schema_index.borrow_mut() = schema::SchemaIndex::default();
        self.document_digests.borrow_mut().clear();
        let mut taxonomy = DimensionTaxonomy::new();

        // Discover every schema first, so that arcs are read only once the
        // schema index covers everything a locator can name. The sources are
        // (path, content) pairs, imported taxonomies before the entrypoint.
        let mut definition_sources = Vec::new();
        self.load_schema_recursive(
            entrypoint,
            &NamespaceRule::Any,
            &mut taxonomy,
            &mut definition_sources,
        )?;
        let schema_index = self.schema_index.borrow();
        schema_index.set_typed_value_types(&mut taxonomy);
        let mut definition_arcs = linkbase::DefinitionArcs::default();
        for (path, content) in &definition_sources {
            linkbase::parse_definition_linkbase(
                content,
                path,
                &mut definition_arcs,
                &schema_index,
            )?;
        }
        definition_arcs.add_to(&mut taxonomy)?;

        Ok(taxonomy)
    }

    fn load_schema_recursive(
        &self,
        path: &str,
        namespace: &NamespaceRule,
        taxonomy: &mut DimensionTaxonomy,
        definition_sources: &mut Vec<(String, String)>,
    ) -> Result<(), TaxonomyLoaderError> {
        // Prevent circular imports without skipping the namespace obligation
        // when two import edges reference the same document.
        if let Some((actual, targets)) = self.visited.borrow().get(path) {
            let target = namespace.target(actual)?;
            if *namespace == NamespaceRule::Any || targets.contains(target) {
                return Ok(());
            }
        }

        let content = self.fetch_content(path)?;
        let actual = schema::target_namespace(&content)?;
        let target = namespace.target(&actual)?;
        self.visited
            .borrow_mut()
            .entry(path.to_string())
            .or_insert_with(|| (actual.clone(), HashSet::new()))
            .1
            .insert(target.to_string());

        // Parse schema for dimension elements and record its declarations so
        // linkbase locators can join them by expanded name.
        schema::parse_schema(
            &content,
            path,
            target,
            taxonomy,
            &mut self.schema_index.borrow_mut(),
        )?;

        for schema_ref in schema::extract_import_refs(&content, path, target)? {
            self.load_schema_recursive(
                &schema_ref.path,
                &schema_ref.namespace,
                taxonomy,
                definition_sources,
            )?;
        }

        // Linkbases can be linked from the schema or embedded in it.
        for linkbase_ref in linkbase::extract_linkbase_refs(&content, path)? {
            if self.document_digests.borrow().contains_key(&linkbase_ref) {
                continue;
            }
            let linkbase = self.fetch_content(&linkbase_ref)?;
            let is_remote =
                linkbase_ref.starts_with("http://") || linkbase_ref.starts_with("https://");
            let location = if is_remote {
                scrub_url_from_message(&linkbase_ref, &linkbase_ref)
            } else {
                linkbase_ref.clone()
            };
            linkbase::check_is_linkbase(&linkbase, &location)?;
            self.add_document(linkbase_ref, linkbase, taxonomy, definition_sources)?;
        }
        self.add_document(path.to_string(), content, taxonomy, definition_sources)?;

        self.loaded_schemas.borrow_mut().insert(path.to_string());

        Ok(())
    }

    /// Records a document of the DTS and, if it holds definition links, loads
    /// the schemas their locators point to.
    fn add_document(
        &self,
        path: String,
        content: String,
        taxonomy: &mut DimensionTaxonomy,
        definition_sources: &mut Vec<(String, String)>,
    ) -> Result<(), TaxonomyLoaderError> {
        self.document_digests.borrow_mut().insert(
            path.clone(),
            format!("{:x}", Sha256::digest(content.as_bytes())),
        );
        let Some(schema_refs) = linkbase::extract_locator_schema_refs(&content, &path)? else {
            return Ok(());
        };
        // Recorded before following the locators: a target schema can refer
        // back to this linkbase.
        definition_sources.push((path, content));
        for schema_ref in schema_refs {
            self.load_schema_recursive(
                &schema_ref,
                &NamespaceRule::Any,
                taxonomy,
                definition_sources,
            )?;
        }
        Ok(())
    }

    fn fetch_content(&self, path: &str) -> Result<String, TaxonomyLoaderError> {
        // Check if it's a URL or local path
        if path.starts_with("http://") || path.starts_with("https://") {
            self.fetch_url(path)
        } else {
            Self::fetch_file(path)
        }
    }

    fn fetch_url(&self, url: &str) -> Result<String, TaxonomyLoaderError> {
        // Validate URL format
        let parsed_url: url::Url = url.parse()?;

        validate_remote_url(&parsed_url)?;

        // Check cache first
        if let Some(ref cache_dir) = self.cache_dir {
            let cache_path = Self::url_to_cache_path(url, cache_dir);
            if cache_path.exists() {
                let content = std::fs::read_to_string(&cache_path).map_err(|e| {
                    TaxonomyLoaderError::Io(cache_path.to_string_lossy().to_string(), e)
                })?;
                self.cache_hits.borrow_mut().insert(url.to_string());
                return Ok(content);
            }
        }

        // Deterministic offline content (acceptance-test seam): used only
        // after a cache miss, written to the cache, and never recorded as
        // a hit. The normal HTTP path below serves all other URLs.
        if let Some(content) = self
            .offline_contents
            .as_ref()
            .and_then(|contents| contents.get(url))
        {
            let content = content.clone();
            if let Some(ref cache_dir) = self.cache_dir {
                let cache_path = Self::url_to_cache_path(url, cache_dir);
                if let Err(e) = Self::write_to_cache(&content, &cache_path) {
                    eprintln!(
                        "Warning: Failed to write cache for {}: {e}",
                        url.parse::<url::Url>().map_or_else(
                            |_| "<invalid url>".to_string(),
                            |parsed| redacted_url(&parsed)
                        )
                    );
                }
            }
            return Ok(content);
        }

        let safe_url = redacted_url(&parsed_url);

        // Offline and feature checks run before any network DNS preflight, so
        // a build without HTTP support never resolves an uncached remote URL.
        if self.offline {
            return Err(TaxonomyLoaderError::HttpError(
                safe_url,
                "network access disabled by the offline policy".into(),
            ));
        }
        let transport = self
            .http_transport
            .clone()
            .or_else(Self::build_http_transport)
            .ok_or_else(|| {
                TaxonomyLoaderError::HttpError(
                    safe_url.clone(),
                    "HTTP support is disabled (enable the `http` feature)".into(),
                )
            })?;

        // Network stage: DNS is resolved only when a fetch is actually needed.
        // An explicitly injected transport is the trust boundary (test doubles
        // and embedders), so the built-client preflight does not run for it.
        if self.http_transport.is_none() {
            validate_remote_url_dns(&parsed_url)?;
        }

        // Fetch content via the configured transport (or its test double).
        // Transport messages can embed the raw URL; scrub it before surfacing.
        let response = transport.fetch(url).map_err(|error| {
            TaxonomyLoaderError::HttpError(safe_url.clone(), scrub_url_from_message(&error, url))
        })?;

        // Check for HTTP errors
        if !response.is_success() {
            return Err(TaxonomyLoaderError::HttpError(
                safe_url.clone(),
                format!("HTTP {}", response.status_text),
            ));
        }

        let content = String::from_utf8(response.body).map_err(|e| {
            TaxonomyLoaderError::HttpError(safe_url.clone(), format!("invalid UTF-8: {e}"))
        })?;

        // Write to cache if configured
        if let Some(ref cache_dir) = self.cache_dir {
            let cache_path = Self::url_to_cache_path(url, cache_dir);
            if let Err(e) = Self::write_to_cache(&content, &cache_path) {
                // Cache write failure is non-fatal, just log it (redacted URL).
                eprintln!("Warning: Failed to write cache for {safe_url}: {e}");
            }
        }

        Ok(content)
    }

    fn write_to_cache(content: &str, cache_path: &Path) -> Result<(), std::io::Error> {
        // Ensure parent directory exists
        if let Some(parent) = cache_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(cache_path, content)
    }

    fn fetch_file(path: &str) -> Result<String, TaxonomyLoaderError> {
        std::fs::read_to_string(path).map_err(|e| TaxonomyLoaderError::Io(path.to_string(), e))
    }

    /// Streams a response body into memory with a hard byte budget enforced
    /// during transfer (not after buffering).
    #[cfg(feature = "http")]
    fn read_capped_body(
        mut response: reqwest::blocking::Response,
        url: &str,
        cap: usize,
    ) -> Result<Vec<u8>, TaxonomyLoaderError> {
        struct CappedSink<'a> {
            buf: Vec<u8>,
            cap: usize,
            exceeded: &'a std::cell::Cell<bool>,
        }
        impl std::io::Write for CappedSink<'_> {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                if self.buf.len().saturating_add(data.len()) > self.cap {
                    self.exceeded.set(true);
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::QuotaExceeded,
                        "response exceeds byte limit",
                    ));
                }
                self.buf.extend_from_slice(data);
                Ok(data.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let exceeded = std::cell::Cell::new(false);
        let mut sink = CappedSink {
            buf: Vec::new(),
            cap,
            exceeded: &exceeded,
        };
        // `copy_to` propagates writer errors, so an over-cap body fails the
        // transfer instead of completing into an oversized buffer. reqwest
        // wraps the writer error in its own decode error, so the quota flag
        // (not the message) identifies the cause deterministically.
        let safe_url = url.parse::<url::Url>().map_or_else(
            |_| "<invalid url>".to_string(),
            |parsed| redacted_url(&parsed),
        );
        match response.copy_to(&mut sink) {
            Err(_) if exceeded.get() => {
                return Err(TaxonomyLoaderError::HttpError(
                    safe_url.clone(),
                    format!("response exceeds {cap} byte limit"),
                ));
            }
            Err(e) => {
                return Err(TaxonomyLoaderError::HttpError(
                    safe_url.clone(),
                    scrub_url_from_message(&e.without_url().to_string(), url),
                ));
            }
            Ok(_) => {}
        }
        if sink.buf.len() > cap {
            return Err(TaxonomyLoaderError::HttpError(
                safe_url,
                format!("response exceeds {cap} byte limit"),
            ));
        }
        Ok(sink.buf)
    }

    fn url_to_cache_path(url: &str, cache_dir: &Path) -> std::path::PathBuf {
        // Hash the URL into the filename: the previous sanitizer mapped
        // distinct URLs onto one file (`/a/b` vs `/a_b`), enabling cache
        // poisoning, and left `\` untouched (path traversal on Windows).
        // SHA-256 is stable across processes and releases (unlike the
        // default hasher), so disk cache entries remain valid; a hex
        // digest has neither collision nor separator problem.
        let mut hasher = Sha256::new();
        hasher.update(url.as_bytes());
        cache_dir.join(format!("{:x}.taxonomy", hasher.finalize()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const TEST_URL: &str = "https://example.com/schema.xsd";
    const MINIMAL_SCHEMA: &str = r#"<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"
        xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
        xmlns:demo="https://example.com/demo"
        targetNamespace="https://example.com/demo">
        <xsd:element name="Axis" substitutionGroup="xbrldt:dimensionItem"/>
    </xsd:schema>"#;

    #[derive(Debug)]
    struct TestTransport {
        response: Result<HttpResponse, String>,
        requested_urls: Mutex<Vec<String>>,
    }

    impl TestTransport {
        fn success(body: &str) -> Self {
            Self::with_response(HttpResponse {
                status: 200,
                status_text: "200 OK".to_string(),
                body: body.as_bytes().to_vec(),
            })
        }

        fn status(status: u16, status_text: &str) -> Self {
            Self::with_response(HttpResponse {
                status,
                status_text: status_text.to_string(),
                body: Vec::new(),
            })
        }

        fn failure(message: &str) -> Self {
            Self {
                response: Err(message.to_string()),
                requested_urls: Mutex::new(Vec::new()),
            }
        }

        fn with_response(response: HttpResponse) -> Self {
            Self {
                response: Ok(response),
                requested_urls: Mutex::new(Vec::new()),
            }
        }

        fn requested_urls(&self) -> Vec<String> {
            self.requested_urls.lock().expect("request log").clone()
        }
    }

    impl HttpTransport for TestTransport {
        fn fetch(&self, url: &str) -> Result<HttpResponse, String> {
            self.requested_urls
                .lock()
                .expect("request log")
                .push(url.to_string());
            self.response.clone()
        }
    }

    fn loader_with_transport(transport: std::sync::Arc<TestTransport>) -> TaxonomyLoader {
        TaxonomyLoader {
            cache_dir: None,
            visited: std::cell::RefCell::new(HashMap::new()),
            cache_hits: std::cell::RefCell::new(HashSet::new()),
            loaded_schemas: std::cell::RefCell::new(HashSet::new()),
            offline_contents: None,
            http_transport: Some(transport),
            offline: false,
            schema_index: std::cell::RefCell::default(),
            document_digests: std::cell::RefCell::default(),
        }
    }

    static RESOLVER_TEST_SERIAL: Mutex<()> = Mutex::new(());

    struct ResolverOverrideGuard {
        _serial: std::sync::MutexGuard<'static, ()>,
    }

    impl ResolverOverrideGuard {
        fn install(resolver: impl Fn(&str, u16) -> ResolveOutcome + Send + Sync + 'static) -> Self {
            let serial = RESOLVER_TEST_SERIAL
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *TEST_RESOLVER
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(std::sync::Arc::new(resolver));
            Self { _serial: serial }
        }
    }

    impl Drop for ResolverOverrideGuard {
        fn drop(&mut self) {
            *TEST_RESOLVER
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        }
    }

    fn public_test_addr() -> std::net::SocketAddr {
        "93.184.216.34:443".parse().expect("test socket address")
    }

    fn wait_until_released(gate: &(Mutex<bool>, std::sync::Condvar)) {
        let (lock, ready) = gate;
        let mut released = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while !*released {
            released = ready
                .wait(released)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    #[test]
    fn test_loader_new() {
        let loader = TaxonomyLoader::new();
        assert!(loader.cache_dir.is_none());
    }

    #[test]
    fn test_loader_with_cache() {
        let loader = TaxonomyLoader::with_cache_dir("/tmp/cache");
        assert!(loader.cache_dir.is_some());
    }

    #[test]
    fn test_url_to_cache_path() {
        let cache_dir = Path::new("/tmp/cache");
        let url_a = "https://xbrl.fasb.org/us-gaap/2024/entire/us-gaap-2024.xsd";
        let url_b = "https://xbrl.fasb.org/us-gaap/2024/entire_us-gaap-2024.xsd";
        let path_a = TaxonomyLoader::url_to_cache_path(url_a, cache_dir);
        let path_b = TaxonomyLoader::url_to_cache_path(url_b, cache_dir);
        // Opaque hex filenames: no separators, no traversal characters.
        for path in [&path_a, &path_b] {
            let name = path.file_name().unwrap().to_string_lossy();
            assert!(name.ends_with(".taxonomy"));
            assert!(!name.contains(['/', '\\', ':', '?', '&', '=']));
        }
        // The old sanitizer collided these two URLs; hashed names must differ.
        assert_ne!(path_a, path_b);
        // Deterministic for the same URL (stable across processes/releases).
        assert_eq!(path_a, TaxonomyLoader::url_to_cache_path(url_a, cache_dir));
    }

    #[test]
    fn test_url_to_cache_path_uses_sha256() {
        // The cache filename must be a stable function of the URL so disk
        // cache entries survive restarts and upgrades.
        let path = TaxonomyLoader::url_to_cache_path(
            "https://xbrl.fasb.org/us-gaap/2024/entire/us-gaap-2024.xsd",
            Path::new("/tmp/cache"),
        );
        let name = path.file_name().unwrap().to_string_lossy();
        assert!(name.ends_with(".taxonomy"));
        let hex = &name[..name.len() - ".taxonomy".len()];
        assert_eq!(hex.len(), 64);
        assert!(hex.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn test_fetch_url_rejects_private_ip() {
        let loader = TaxonomyLoader::new();
        for url in [
            "http://127.0.0.1/admin.xsd",
            "http://10.0.0.5/schema.xsd",
            "https://192.168.1.1/schema.xsd",
            "http://localhost/schema.xsd",
            "https://user:pass@example.com/schema.xsd",
            "http://[::1]/schema.xsd",
            "http://[fe80::1]/schema.xsd",
            "http://[fd00::1]/schema.xsd",
            "http://[::ffff:127.0.0.1]/schema.xsd",
            "http://localhost./schema.xsd",
            "http://example.local./schema.xsd",
            "http://100.64.0.1/schema.xsd",
            "http://169.254.169.254/latest/meta-data",
            "http://0.0.0.0/schema.xsd",
            "http://0.1.2.3/schema.xsd",
            "http://192.0.2.1/schema.xsd",
            "http://198.51.100.7/schema.xsd",
            "http://203.0.113.9/schema.xsd",
            "http://[fec0::1]/schema.xsd",
            "http://[2001:db8::1]/schema.xsd",
        ] {
            assert!(
                matches!(
                    loader.fetch_url(url),
                    Err(TaxonomyLoaderError::UnsupportedUrl(_))
                ),
                "expected UnsupportedUrl for {url}"
            );
        }
    }

    #[test]
    fn test_fetch_url_invalid_scheme() {
        let loader = TaxonomyLoader::new();
        let result = loader.fetch_url("ftp://example.com/test.xsd");

        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            TaxonomyLoaderError::UnsupportedUrl(_)
        ));
    }

    /// Serves one HTTP response on loopback and returns its socket address.
    /// The response deliberately omits `Content-Length` (chunked framing) so
    /// the client cannot rely on the header fast path.
    #[cfg(feature = "http")]
    fn serve_one_chunked_response(body: Vec<u8>) -> std::net::SocketAddr {
        use std::io::{Read, Write};
        let listener =
            std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback for test server");
        let addr = listener.local_addr().expect("local addr");
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept test connection");
            let mut request = vec![0u8; 4096];
            let _ = stream.read(&mut request);
            let header = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n",
                body.len()
            );
            stream
                .write_all(header.as_bytes())
                .expect("write test header");
            stream.write_all(&body).expect("write test body");
            stream
                .write_all(b"\r\n0\r\n\r\n")
                .expect("write test terminator");
        });
        addr
    }

    #[cfg(feature = "http")]
    fn get_loopback_response(addr: std::net::SocketAddr) -> reqwest::blocking::Response {
        // Plain client with the default resolver: loopback is reachable here
        // because this bypasses `validate_remote_url` (which would reject it).
        reqwest::blocking::Client::builder()
            .no_proxy()
            .build()
            .expect("loopback client")
            .get(format!("http://{addr}/schema.xsd"))
            .send()
            .expect("loopback request in test")
    }

    #[cfg(feature = "http")]
    #[test]
    fn test_read_capped_body_accepts_small_body() {
        let addr = serve_one_chunked_response(b"hello".to_vec());
        let response = get_loopback_response(addr);
        let body = TaxonomyLoader::read_capped_body(response, "http://test/schema.xsd", 16)
            .expect("small body must pass");
        assert_eq!(body, b"hello");
    }

    #[cfg(feature = "http")]
    #[test]
    fn test_read_capped_body_fails_before_eof() {
        use std::io::Write as _;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::mpsc;

        // The server sends an over-cap chunk and withholds the chunked
        // terminator until the client has already reported its error. A
        // full-buffering implementation would block waiting for EOF and fail
        // with a timeout, not the byte-limit quota error.
        let terminator_sent = std::sync::Arc::new(AtomicBool::new(false));
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let flag = terminator_sent.clone();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0_u8; 1024];
            let _ = std::io::Read::read(&mut stream, &mut buf);
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: application/xml\r\n\r\n",
                )
                .expect("headers");
            stream.write_all(b"400\r\n").expect("chunk size");
            stream.write_all(&vec![b'x'; 1024]).expect("chunk body");
            stream.write_all(b"\r\n").expect("chunk end");
            stream.flush().expect("flush chunk");
            // Hold EOF until the client should already have failed.
            let _ = release_rx.recv_timeout(Duration::from_secs(10));
            flag.store(true, Ordering::SeqCst);
            let _ = stream.write_all(b"0\r\n\r\n");
        });

        let response = get_loopback_response(addr);
        let err = TaxonomyLoader::read_capped_body(response, "http://test/schema.xsd", 16)
            .expect_err("over-cap body must fail");
        assert!(
            matches!(err, TaxonomyLoaderError::HttpError(_, ref message) if message.contains("byte limit")),
            "expected byte-limit HttpError, got {err:?}"
        );
        assert!(
            !terminator_sent.load(Ordering::SeqCst),
            "the client must report the quota error before the server sends EOF"
        );

        let _ = release_tx.send(());
        let _ = handle.join();
    }

    #[test]
    fn test_cache_hit_tracking_records_a_successful_cache_read() {
        let cache_dir = tempfile::tempdir().expect("temp cache dir");
        let url = "https://example.com/schema.xsd";
        let cache_path = TaxonomyLoader::url_to_cache_path(url, cache_dir.path());
        TaxonomyLoader::write_to_cache("cached schema", &cache_path).expect("seed cache");

        let loader = TaxonomyLoader::with_cache_dir(cache_dir.path());
        assert_eq!(loader.fetch_url(url).expect("cache read"), "cached schema");
        assert!(loader.cache_hits().contains(url));
    }

    #[test]
    fn test_cache_miss_writes_offline_content_without_recording_a_hit() {
        let cache_dir = tempfile::tempdir().expect("temp cache dir");
        let url = "https://example.com/schema.xsd";
        let loader = TaxonomyLoader::with_cache_dir_and_offline_content(
            cache_dir.path(),
            url,
            "offline schema",
        );

        let content = loader.fetch_url(url).expect("offline content");
        assert_eq!(content, "offline schema");
        assert!(
            loader.cache_hits().is_empty(),
            "cache miss must not be recorded as a hit"
        );

        let cache_path = TaxonomyLoader::url_to_cache_path(url, cache_dir.path());
        assert!(
            cache_path.is_file(),
            "cache miss did not write a cache file"
        );
        assert_eq!(
            std::fs::read_to_string(cache_path).expect("read cache file"),
            "offline schema"
        );
    }

    #[test]
    fn test_loaded_schema_tracking_records_recursive_imports() {
        let fixture_dir = tempfile::tempdir().expect("temp fixture dir");
        let root = fixture_dir.path().join("root.xsd");
        let imported = fixture_dir.path().join("imported.xsd");
        std::fs::write(
            &root,
            r#"<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema">
                <xsd:import schemaLocation="imported.xsd"/>
            </xsd:schema>"#,
        )
        .expect("write root schema");
        std::fs::write(
            &imported,
            r#"<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"/>"#,
        )
        .expect("write imported schema");

        let loader = TaxonomyLoader::new();
        loader
            .load(&root.to_string_lossy())
            .expect("load with import");
        let resolved = loader.loaded_schemas();
        assert!(resolved.iter().any(|path| path.ends_with("root.xsd")));
        assert!(resolved.iter().any(|path| path.ends_with("imported.xsd")));
    }

    #[test]
    fn test_reusing_loader_resolves_entrypoint_again() {
        let fixture_dir = tempfile::tempdir().expect("temp fixture dir");
        let schema = fixture_dir.path().join("dimension.xsd");
        std::fs::write(
            &schema,
            r#"<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"
                xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
                xmlns:demo="https://example.com/demo"
                targetNamespace="https://example.com/demo">
                <xsd:element name="Axis" substitutionGroup="xbrldt:dimensionItem"/>
            </xsd:schema>"#,
        )
        .expect("write schema");

        let loader = TaxonomyLoader::new();
        let entrypoint = schema.to_string_lossy().into_owned();
        assert!(
            !loader
                .load(&entrypoint)
                .expect("first load")
                .dimensions
                .is_empty()
        );
        // Without clearing per-load state, the second load would no-op.
        assert!(
            !loader
                .load(&entrypoint)
                .expect("second load")
                .dimensions
                .is_empty()
        );
    }

    #[test]
    fn test_remote_schema_uses_deterministic_transport() {
        let transport = std::sync::Arc::new(TestTransport::success(MINIMAL_SCHEMA));
        let loader = loader_with_transport(transport.clone());
        let taxonomy = loader.load(TEST_URL).expect("load via transport");

        assert!(
            taxonomy
                .dimensions
                .contains_key("{https://example.com/demo}Axis"),
            "remote schema did not populate its dimension"
        );
        assert_eq!(transport.requested_urls(), vec![TEST_URL.to_string()]);
    }

    #[test]
    fn test_remote_status_failure_is_reported() {
        let transport = std::sync::Arc::new(TestTransport::status(404, "404 Not Found"));
        let loader = loader_with_transport(transport.clone());
        let result = loader.fetch_url(TEST_URL);

        match result {
            Err(TaxonomyLoaderError::HttpError(url, detail))
                if url == TEST_URL && detail == "HTTP 404 Not Found" => {}
            Err(error) => panic!("unexpected taxonomy-loader error: {error}"),
            Ok(_) => panic!("a non-success response unexpectedly succeeded"),
        }
        assert_eq!(transport.requested_urls(), vec![TEST_URL.to_string()]);
    }

    #[test]
    fn test_remote_transport_failure_is_reported() {
        let transport = std::sync::Arc::new(TestTransport::failure("synthetic transport failure"));
        let loader = loader_with_transport(transport.clone());
        let result = loader.fetch_url(TEST_URL);

        match result {
            Err(TaxonomyLoaderError::HttpError(url, detail))
                if url == TEST_URL && detail == "synthetic transport failure" => {}
            Err(error) => panic!("unexpected taxonomy-loader error: {error}"),
            Ok(_) => panic!("a transport failure unexpectedly succeeded"),
        }
        assert_eq!(transport.requested_urls(), vec![TEST_URL.to_string()]);
    }

    #[test]
    fn test_unsupported_scheme_is_rejected_before_transport() {
        let transport = std::sync::Arc::new(TestTransport::success(MINIMAL_SCHEMA));
        let loader = loader_with_transport(transport.clone());
        let result = loader.fetch_url("ftp://example.com/test.xsd");

        assert!(
            matches!(result, Err(TaxonomyLoaderError::UnsupportedUrl(_))),
            "unsupported URL scheme was not rejected"
        );
        assert!(
            transport.requested_urls().is_empty(),
            "unsupported URL scheme reached the transport"
        );
    }

    #[test]
    fn loads_shared_dimension_fixture_with_linkbase() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/synthetic/taxonomy/standard-location-01/schema.xsd");
        let taxonomy = TaxonomyLoader::new()
            .load(path.to_string_lossy().as_ref())
            .expect("load shared fixture");

        assert_eq!(
            taxonomy.dimension_domains["{http://example.com/demo}ScenarioAxis"],
            ["{http://example.com/demo}ScenarioDomain".to_string()].into()
        );
        let domain = taxonomy
            .domains
            .get("{http://example.com/demo}ScenarioDomain")
            .expect("domain");
        assert!(
            domain
                .members
                .contains_key("{http://example.com/demo}ScenarioActualMember")
        );
        assert!(
            domain
                .members
                .contains_key("{http://example.com/demo}ScenarioForecastMember")
        );

        // The Actual -> Child arc extends the same domain and records the
        // parent link instead of creating a parentless sibling domain.
        let child = domain
            .members
            .get("{http://example.com/demo}ScenarioActualChildMember")
            .expect("child member");
        assert_eq!(
            child.parent.as_deref(),
            Some("{http://example.com/demo}ScenarioActualMember"),
            "the child member records its parent"
        );
        let hosts = taxonomy
            .domains
            .iter()
            .filter(|(_, d)| {
                d.members
                    .contains_key("{http://example.com/demo}ScenarioActualChildMember")
            })
            .count();
        assert_eq!(hosts, 1, "a member belongs to exactly one domain");
    }

    #[test]
    fn offline_policy_refuses_network_but_serves_cache_and_content() {
        let cache_dir = tempfile::tempdir().expect("temp cache dir");
        let url = "https://example.com/offline/schema.xsd";
        let fixture = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/synthetic/taxonomy/remote-01/schema.xsd"),
        )
        .expect("remote fixture");

        // Deterministic content resolves without a socket and is cached.
        let loader = TaxonomyLoader::with_cache_dir_and_offline_content(
            cache_dir.path(),
            url,
            fixture.clone(),
        );
        let first = loader.load(url).expect("offline content load");
        assert!(
            first
                .dimensions
                .contains_key("{http://example.com/remote}RegionAxis")
        );

        // A plain offline loader refuses the same URL instead of networking.
        let offline = TaxonomyLoader::offline();
        let error = offline
            .load("https://example.com/not-cached.xsd")
            .expect_err("offline policy must refuse a network fetch");
        assert!(
            matches!(error, TaxonomyLoaderError::HttpError(_, ref message)
                if message.contains("offline policy")),
            "expected offline-policy error, got {error:?}"
        );

        // Local paths still resolve under the offline policy.
        let local = TaxonomyLoader::offline()
            .load(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../fixtures/synthetic/taxonomy/standard-location-01/schema.xsd")
                    .to_string_lossy()
                    .as_ref(),
            )
            .expect("local load under offline policy");
        assert!(
            local
                .dimensions
                .contains_key("{http://example.com/demo}ScenarioAxis")
        );
    }
    #[test]
    fn linkbase_joins_default_namespace_schema_by_element_id_index() {
        let fixture_dir = tempfile::tempdir().expect("temp fixture dir");
        let schema = fixture_dir.path().join("schema.xsd");
        let linkbase = fixture_dir.path().join("definition.xml");
        std::fs::write(
            &schema,
            r#"<?xml version="1.0"?>
<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"
            xmlns:xbrli="http://www.xbrl.org/2003/instance"
            xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
            xmlns:link="http://www.xbrl.org/2003/linkbase"
            xmlns:xlink="http://www.w3.org/1999/xlink"
            xmlns="http://example.com/default-ns"
            targetNamespace="http://example.com/default-ns"
            elementFormDefault="qualified">
  <xsd:annotation><xsd:appinfo>
    <link:linkbaseRef xlink:href="definition.xml"/>
  </xsd:appinfo></xsd:annotation>
  <xsd:element name="Table" id="table_id"
               substitutionGroup="xbrldt:hypercubeItem" type="xsd:string"/>
  <xsd:element name="Axis" id="axis_id"
               substitutionGroup="xbrldt:dimensionItem" type="xsd:string"/>
  <xsd:element name="Domain" id="domain_id" type="xbrli:domainItemType"/>
  <xsd:element name="Member" id="member_id" type="xbrli:domainItemType"/>
</xsd:schema>"#,
        )
        .expect("write schema");
        std::fs::write(
            &linkbase,
            r#"<?xml version="1.0"?>
<link:linkbase xmlns:link="http://www.xbrl.org/2003/linkbase"
               xmlns:xlink="http://www.w3.org/1999/xlink"
               xmlns:other="http://example.com/default-ns">
  <link:definitionLink xlink:type="extended">
    <link:loc xlink:type="locator" xlink:label="table" xlink:href="schema.xsd#table_id"/>
    <link:loc xlink:type="locator" xlink:label="axis" xlink:href="schema.xsd#axis_id"/>
    <link:loc xlink:type="locator" xlink:label="domain" xlink:href="schema.xsd#domain_id"/>
    <link:loc xlink:type="locator" xlink:label="member" xlink:href="schema.xsd#member_id"/>
    <link:definitionArc xlink:type="arc"
        xlink:arcrole="http://xbrl.org/int/dim/arcrole/hypercube-dimension"
        xlink:from="table" xlink:to="axis"/>
    <link:definitionArc xlink:type="arc"
        xlink:arcrole="http://xbrl.org/int/dim/arcrole/dimension-domain"
        xlink:from="axis" xlink:to="domain"/>
    <link:definitionArc xlink:type="arc"
        xlink:arcrole="http://xbrl.org/int/dim/arcrole/domain-member"
        xlink:from="domain" xlink:to="member" order="1"/>
  </link:definitionLink>
</link:linkbase>"#,
        )
        .expect("write linkbase");

        let taxonomy = TaxonomyLoader::new()
            .load(&schema.to_string_lossy())
            .expect("load default-namespace taxonomy");
        let axis = "{http://example.com/default-ns}Axis";
        let domain_key = "{http://example.com/default-ns}Domain";
        let member_key = "{http://example.com/default-ns}Member";
        assert!(taxonomy.dimensions.contains_key(axis));
        assert!(
            taxonomy
                .hypercubes
                .contains_key("{http://example.com/default-ns}Table")
        );
        assert_eq!(
            taxonomy.dimension_domains[axis],
            [domain_key.to_string()].into()
        );
        let domain = taxonomy
            .domains
            .get(domain_key)
            .expect("domain joined by id index");
        assert!(domain.members.contains_key(member_key));
    }

    #[test]
    fn linkbase_locator_id_resolves_when_linkbase_uses_a_different_prefix() {
        let fixture_dir = tempfile::tempdir().expect("temp fixture dir");
        let schema = fixture_dir.path().join("schema.xsd");
        let linkbase = fixture_dir.path().join("definition.xml");
        std::fs::write(
            &schema,
            r#"<?xml version="1.0"?>
<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"
            xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
            xmlns:link="http://www.xbrl.org/2003/linkbase"
            xmlns:xlink="http://www.w3.org/1999/xlink"
            xmlns:alpha="http://example.com/prefix-mismatch"
            targetNamespace="http://example.com/prefix-mismatch">
  <xsd:annotation><xsd:appinfo>
    <link:linkbaseRef xlink:href="definition.xml"/>
  </xsd:appinfo></xsd:annotation>
  <xsd:element name="Axis" id="alpha_Axis"
               substitutionGroup="xbrldt:dimensionItem" type="xsd:string"/>
  <xsd:element name="Domain" id="alpha_Domain"
               type="http://www.xbrl.org/2003/instance/domainItemType"/>
</xsd:schema>"#,
        )
        .expect("write schema");
        std::fs::write(
            &linkbase,
            r#"<?xml version="1.0"?>
<link:linkbase xmlns:link="http://www.xbrl.org/2003/linkbase"
               xmlns:xlink="http://www.w3.org/1999/xlink"
               xmlns:beta="http://example.com/prefix-mismatch">
  <link:definitionLink xlink:type="extended">
    <link:loc xlink:type="locator" xlink:label="axis" xlink:href="schema.xsd#alpha_Axis"/>
    <link:loc xlink:type="locator" xlink:label="domain" xlink:href="schema.xsd#alpha_Domain"/>
    <link:definitionArc xlink:type="arc"
        xlink:arcrole="http://xbrl.org/int/dim/arcrole/dimension-domain"
        xlink:from="axis" xlink:to="domain"/>
  </link:definitionLink>
</link:linkbase>"#,
        )
        .expect("write linkbase");

        let taxonomy = TaxonomyLoader::new()
            .load(&schema.to_string_lossy())
            .expect("load prefix-mismatch taxonomy");
        let axis = "{http://example.com/prefix-mismatch}Axis";
        let domain = "{http://example.com/prefix-mismatch}Domain";
        assert!(taxonomy.dimensions.contains_key(axis));
        assert_eq!(
            taxonomy.dimension_domains[axis],
            [domain.to_string()].into()
        );
        assert!(taxonomy.domains.contains_key(domain));
    }

    #[test]
    fn deadline_bounds_blocking_work() {
        let fast = run_with_deadline(Duration::from_secs(1), || 42);
        assert_eq!(fast, Some(42));

        let slow = run_with_deadline(Duration::from_millis(30), || {
            std::thread::sleep(Duration::from_millis(300));
            7
        });
        assert_eq!(slow, None, "a stalled lookup must hit the deadline");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn resolver_fast_lookup_returns_addresses() {
        let expected = public_test_addr();
        let _guard = ResolverOverrideGuard::install(move |host, port| {
            assert_eq!(host, "example.com");
            assert_eq!(port, 443);
            Ok(vec![expected])
        });

        let sync_outcome = resolve_blocking("example.com", 443, Duration::from_secs(1))
            .expect("fast sync lookup")
            .expect("sync addresses");
        assert_eq!(sync_outcome, vec![expected]);

        let async_outcome = resolve_async("example.com", 443, Duration::from_secs(1))
            .await
            .expect("fast async lookup");
        assert_eq!(async_outcome, vec![expected]);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn resolver_slow_lookup_times_out_within_deadline() {
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let _guard = ResolverOverrideGuard::install(move |_, _| {
            std::thread::sleep(Duration::from_millis(500));
            let _ = done_tx.send(());
            Ok(vec![public_test_addr()])
        });

        let started = std::time::Instant::now();
        assert!(
            resolve_blocking("slow.example", 443, Duration::from_millis(40)).is_none(),
            "slow sync lookup must time out"
        );
        assert!(started.elapsed() < Duration::from_millis(300));

        let started = std::time::Instant::now();
        let error = resolve_async("slow.example", 443, Duration::from_millis(40))
            .await
            .expect_err("slow async lookup must time out");
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_millis(300));

        done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("sync worker finished");
        done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("async worker finished");
    }

    #[test]
    fn resolver_saturation_fails_closed_without_spawning_workers() {
        let gate = std::sync::Arc::new((Mutex::new(false), std::sync::Condvar::new()));
        let worker_gate = std::sync::Arc::clone(&gate);
        let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();
        let _guard = ResolverOverrideGuard::install(move |_, _| {
            let _ = started_tx.send(());
            wait_until_released(&worker_gate);
            Ok(vec![public_test_addr()])
        });

        let mut receivers = Vec::new();
        for _ in 0..DNS_WORKERS {
            let (tx, rx) = std::sync::mpsc::channel();
            assert!(submit("blocked.example", 443, ResolveResponder::Sync(tx)));
            receivers.push(rx);
        }
        for _ in 0..DNS_WORKERS {
            started_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("worker entered override");
        }

        for _ in 0..DNS_QUEUE {
            let (tx, rx) = std::sync::mpsc::channel();
            assert!(submit("queued.example", 443, ResolveResponder::Sync(tx)));
            receivers.push(rx);
        }
        let (overflow_tx, _overflow_rx) = std::sync::mpsc::channel();
        assert!(
            !submit("overflow.example", 443, ResolveResponder::Sync(overflow_tx)),
            "a saturated queue must fail closed"
        );

        {
            let (lock, ready) = &*gate;
            *lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
            ready.notify_all();
        }
        for rx in receivers {
            let outcome = rx
                .recv_timeout(Duration::from_secs(2))
                .expect("worker response");
            assert!(outcome.is_ok());
        }
    }

    #[test]
    fn resolver_teardown_ignores_dropped_receivers() {
        let gate = std::sync::Arc::new((Mutex::new(false), std::sync::Condvar::new()));
        let worker_gate = std::sync::Arc::clone(&gate);
        let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();
        let _guard = ResolverOverrideGuard::install(move |_, _| {
            let _ = started_tx.send(());
            wait_until_released(&worker_gate);
            Ok(vec![public_test_addr()])
        });

        let (sync_tx, sync_rx) = std::sync::mpsc::channel();
        assert!(submit(
            "drop-sync.example",
            443,
            ResolveResponder::Sync(sync_tx)
        ));
        let (async_tx, async_rx) = tokio::sync::oneshot::channel();
        assert!(submit(
            "drop-async.example",
            443,
            ResolveResponder::Async(async_tx)
        ));
        for _ in 0..DNS_WORKERS {
            started_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("worker entered override");
        }
        drop(sync_rx);
        drop(async_rx);
        {
            let (lock, ready) = &*gate;
            *lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
            ready.notify_all();
        }

        let (first_tx, first_rx) = std::sync::mpsc::channel();
        let (second_tx, second_rx) = std::sync::mpsc::channel();
        assert!(submit(
            "after-teardown-1.example",
            443,
            ResolveResponder::Sync(first_tx)
        ));
        assert!(submit(
            "after-teardown-2.example",
            443,
            ResolveResponder::Sync(second_tx)
        ));
        assert!(
            first_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("worker response after dropped receiver")
                .is_ok()
        );
        assert!(
            second_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("second worker response after dropped receiver")
                .is_ok()
        );
    }

    #[cfg(not(feature = "http"))]
    #[test]
    fn http_disabled_uncached_remote_url_does_not_resolve_dns() {
        let _guard = ResolverOverrideGuard::install(|_, _| {
            panic!("DNS resolver must not run when HTTP support is disabled")
        });
        let loader = TaxonomyLoader::new();
        let error = loader
            .fetch_url("https://example.com/uncached-schema.xsd?token=secret")
            .expect_err("http-disabled fetch must fail");
        assert!(
            matches!(
                error,
                TaxonomyLoaderError::HttpError(ref url, ref message)
                    if url == "https://example.com/uncached-schema.xsd"
                        && message.contains("HTTP support is disabled")
            ),
            "expected disabled-HTTP error, got {error:?}"
        );
    }

    #[test]
    fn offline_uncached_remote_url_does_not_resolve_dns() {
        let _guard = ResolverOverrideGuard::install(|_, _| {
            panic!("DNS resolver must not run under the offline policy")
        });
        let loader = TaxonomyLoader::offline();
        let error = loader
            .fetch_url("https://example.com/uncached-offline.xsd?token=secret")
            .expect_err("offline fetch must fail");
        assert!(
            matches!(
                error,
                TaxonomyLoaderError::HttpError(ref url, ref message)
                    if url == "https://example.com/uncached-offline.xsd"
                        && message.contains("offline policy")
            ),
            "expected offline-policy error, got {error:?}"
        );
    }

    #[test]
    fn transport_error_scrub_hides_credentials_and_query() {
        let raw = "https://user:secret@example.com/tax.xsd?token=abc";
        let scrubbed = scrub_url_from_message(&format!("request to {raw} failed"), raw);
        assert!(!scrubbed.contains("secret"), "password leaked: {scrubbed}");
        assert!(!scrubbed.contains("token"), "query leaked: {scrubbed}");
        assert!(
            scrubbed.contains("https://example.com/tax.xsd"),
            "redacted URL missing: {scrubbed}"
        );
    }

    #[test]
    fn redacted_url_hides_credentials_query_and_fragment() {
        let url =
            url::Url::parse("https://user:secret@example.com/tax.xsd?token=abc#frag").expect("url");
        let redacted = redacted_url(&url);
        assert!(!redacted.contains("secret"), "password leaked: {redacted}");
        assert!(!redacted.contains("token"), "query leaked: {redacted}");
        assert!(!redacted.contains("frag"), "fragment leaked: {redacted}");
        assert!(redacted.contains("example.com"));
    }

    #[test]
    fn allowlist_rejection_does_not_echo_credentials_or_query() {
        let url = url::Url::parse("https://example.com/tax.xsd?token=abc").expect("url");
        let error = validate_allowlist_value(&url, "example.com", Some("allowed.example"))
            .expect_err("host not allowlisted");
        let message = error.to_string();
        assert!(!message.contains("token"), "query leaked: {message}");
    }
}
