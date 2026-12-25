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
//! # let directory = tempfile::tempdir()?;
//! let path = directory.path().join("demo.xsd");
//! std::fs::write(
//!     &path,
//!     r#"<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"
//!         xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
//!         targetNamespace="http://example.com/demo">
//!       <xsd:element name="RegionAxis" substitutionGroup="xbrldt:dimensionItem"/>
//!     </xsd:schema>"#,
//! )?;
//!
//! let taxonomy = load_taxonomy(&path.to_string_lossy())?;
//! taxonomy.dimensions.get("{http://example.com/demo}RegionAxis").ok_or("missing RegionAxis")?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Loading from a URL
//!
//! Fetching `http` and `https` documents needs the opt-in `http` feature. A
//! build without it returns [`TaxonomyLoaderError::HttpError`] for every remote
//! document, including those a local schema refers to, unless the document is in
//! the loader's cache.
//!
//! ```no_run
//! use xbrlkit_taxonomy_loader::TaxonomyLoader;
//!
//! let loader = TaxonomyLoader::with_cache_dir("taxonomy-cache");
//! let taxonomy = loader.load("https://xbrl.fasb.org/us-gaap/2024/entire/us-gaap-entryPoint-std-2024.xsd")?;
//! # Ok::<(), xbrlkit_taxonomy_loader::TaxonomyLoaderError>(())
//! ```
//!
//! Loading blocks the calling thread, and the HTTP client can panic on a thread
//! that is running an async runtime. In async code, create, use and drop the
//! loader inside `tokio::task::spawn_blocking` or an equivalent.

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
use std::io::Write as _;
use std::net::ToSocketAddrs;
use std::path::Path;
use std::time::Duration;

/// Default timeout for HTTP requests (30 seconds).
#[cfg(feature = "http")]
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum taxonomy document size accepted from a remote host (10 MiB).
#[cfg(feature = "http")]
const MAX_REMOTE_BYTES: usize = 10 * 1024 * 1024;

/// Maximum local taxonomy document size (256 MiB). Far above any published
/// schema or definition linkbase; it only bounds memory for a hostile reference.
const MAX_LOCAL_BYTES: u64 = 256 * 1024 * 1024;

/// Maximum length of an import/include chain. Circular references are caught by
/// the visited set, so this only bounds the stack for a non-circular chain.
const MAX_IMPORT_DEPTH: usize = 128;

/// Maximum HTTP redirects followed for a taxonomy fetch.
#[cfg(feature = "http")]
const MAX_REDIRECTS: usize = 5;

/// Loopback address that tests may connect to, so that they can exercise the
/// real client. Every other loopback address stays refused.
#[cfg(test)]
const TEST_PUBLIC_IP: std::net::IpAddr =
    std::net::IpAddr::V4(std::net::Ipv4Addr::new(127, 0, 0, 2));

/// Returns true for an address that is not globally routable unicast.
///
/// IPv4 is a denylist of the special-purpose ranges. IPv6 accepts only global
/// unicast (`2000::/3`) outside its special-purpose ranges. IPv4-mapped, NAT64
/// (`64:ff9b::/96`) and 6to4 addresses reach the IPv4 address they embed, so
/// that address decides. A NAT64 gateway using a prefix taken from its
/// operator's own global range cannot be recognized.
fn is_non_public_ip(ip: std::net::IpAddr) -> bool {
    #[cfg(test)]
    if ip == TEST_PUBLIC_IP {
        return false;
    }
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
        std::net::IpAddr::V6(v6) => match v6.segments() {
            [0, 0, 0, 0, 0, 0xffff, high, low]
            | [0x64, 0xff9b, 0, 0, 0, 0, high, low]
            | [0x2002, high, low, ..] => {
                let bits = (u32::from(high) << 16) | u32::from(low);
                is_non_public_ip(std::net::IpAddr::V4(bits.into()))
            }
            // Protocol assignments with Teredo (2001::/23) and documentation.
            [0x2001, 0..=0x01ff | 0x0db8, ..] | [0x3fff, 0..=0x0fff, ..] => true,
            [first, ..] => first & 0xe000 != 0x2000,
        },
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

fn resolve_blocking(host: &str, port: u16, timeout: Duration) -> ResolveOutcome {
    let (tx, rx) = std::sync::mpsc::channel();
    if !submit(host, port, ResolveResponder::Sync(tx)) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            "resolver queue is full",
        ));
    }
    rx.recv_timeout(timeout)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "lookup timed out"))?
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
/// validation-vs-connect rebinding window). A failed, timed out or refused
/// lookup also stops the fetch, but as an HTTP error: the URL itself is fine.
/// This stage performs network I/O, so it runs only on the actual fetch path —
/// never on a cache hit.
fn validate_remote_url_dns(url: &url::Url) -> Result<(), TaxonomyLoaderError> {
    let Some(host) = url.host_str() else {
        return Err(TaxonomyLoaderError::UnsupportedUrl(redacted_url(url)));
    };
    let host = host
        .trim_end_matches('.')
        .trim_start_matches('[')
        .trim_end_matches(']');
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs = resolve_blocking(host, port, DNS_RESOLVE_TIMEOUT).map_err(|e| {
        TaxonomyLoaderError::HttpError(redacted_url(url), format!("DNS resolution failed: {e}"))
    })?;
    if addrs.iter().any(|addr| is_non_public_ip(addr.ip())) {
        return Err(TaxonomyLoaderError::UnsupportedUrl(redacted_url(url)));
    }
    Ok(())
}

/// URL text safe for error messages and logs: credentials and query/fragment
/// removed so secrets cannot leak through diagnostics.
fn redacted_url(url: &url::Url) -> String {
    let mut sanitized = url.clone();
    // Setters fail on URLs that cannot carry credentials (`file://host/x`), so
    // call them only when there is something to remove.
    if (!url.username().is_empty() && sanitized.set_username("").is_err())
        || (url.password().is_some() && sanitized.set_password(None).is_err())
    {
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
        let response = self.client.get(url).send().map_err(|e| {
            // The top-level message is only "error sending request"; the
            // cause, such as a DNS failure, is in the source chain.
            let error = e.without_url();
            let causes: Vec<String> =
                std::iter::successors(Some(&error as &dyn std::error::Error), |e| e.source())
                    .map(ToString::to_string)
                    .collect();
            scrub_url_from_message(&causes.join(": "), url)
        })?;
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
/// Remote documents need the opt-in `http` feature and are fetched again on
/// each call; use [`TaxonomyLoader::with_cache_dir`] to keep them.
///
/// # Errors
///
/// Returns an error if the taxonomy cannot be loaded or parsed, or if it needs
/// a remote document and the `http` feature is off.
pub fn load_taxonomy(entrypoint: &str) -> Result<DimensionTaxonomy, TaxonomyLoaderError> {
    let loader = TaxonomyLoader::new();
    loader.load(entrypoint)
}

/// XBRL taxonomy loader with optional caching support.
///
/// Creating a loader does no I/O and is safe in async code. Loading blocks; see
/// the crate documentation for use with an async runtime.
#[derive(Debug, Clone)]
pub struct TaxonomyLoader {
    cache_dir: Option<std::path::PathBuf>,
    /// Path to the `targetNamespace` of each schema and the target namespaces it
    /// was read under. A schema without one has that of each including schema.
    visited: std::cell::RefCell<HashMap<String, (String, HashSet<String>)>>,
    cache_hits: std::cell::RefCell<HashSet<String>>,
    loaded_schemas: std::cell::RefCell<HashSet<String>>,
    cache_write_errors: std::cell::RefCell<BTreeMap<String, String>>,
    offline_contents: Option<HashMap<String, String>>,
    /// Injected transport, trusted to enforce its own network policy.
    http_transport: Option<std::sync::Arc<dyn HttpTransport>>,
    /// HTTP client built by the first fetch. A blocking client must not be
    /// built on an async runtime's thread, so constructors never build it.
    http_client: std::cell::OnceCell<std::sync::Arc<dyn HttpTransport>>,
    /// Runtime network policy: when true, URL fetches fail instead of
    /// opening a socket (cache and offline content still resolve).
    offline: bool,
    /// When set, local documents must be direct children of this directory.
    local_root: Option<std::path::PathBuf>,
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
            cache_write_errors: std::cell::RefCell::default(),
            offline_contents: None,
            http_transport: None,
            http_client: std::cell::OnceCell::new(),
            offline: false,
            local_root: None,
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
        offline_contents.insert(xml_util::normalize_location(&url.into()), content.into());
        Self::with_cache_dir_and_offline_contents(path.into(), Some(offline_contents))
    }

    fn with_cache_dir_and_offline_contents(
        cache_dir: std::path::PathBuf,
        offline_contents: Option<HashMap<String, String>>,
    ) -> Self {
        Self {
            cache_dir: Some(cache_dir),
            offline_contents,
            ..Self::new()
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
            ..Self::with_cache_dir(path)
        }
    }

    /// Confines local documents to the direct children of `root`.
    ///
    /// Use this when the entrypoint schema is untrusted, as in a filed
    /// submission: a schema or linkbase reference that leads to any other
    /// local file, through `..` or into a subdirectory, fails the load.
    /// Remote references and the cache are not affected. `root` must exist when
    /// this is called, or a load can be refused.
    #[must_use]
    pub fn with_local_root(self, root: impl AsRef<Path>) -> Self {
        // Same spelling as the document paths it is compared with.
        Self {
            local_root: Some(xml_util::directory_location(root.as_ref()).into()),
            ..self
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

    /// Returns the documents that loaded but could not be written to the
    /// cache, as redacted URL to reason.
    ///
    /// These loads are complete, but a later offline load will miss them.
    #[must_use]
    pub fn cache_write_errors(&self) -> BTreeMap<String, String> {
        self.cache_write_errors.borrow().clone()
    }

    /// Builds the HTTP transport with proper configuration.
    #[cfg(feature = "http")]
    fn build_http_transport() -> Result<std::sync::Arc<dyn HttpTransport>, String> {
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
            .map(|client| {
                std::sync::Arc::new(ReqwestTransport { client })
                    as std::sync::Arc<dyn HttpTransport>
            })
            .map_err(|e| format!("cannot create the HTTP client: {e}"))
    }

    /// Refuses to fetch when the http feature is disabled.
    #[cfg(not(feature = "http"))]
    fn build_http_transport() -> Result<std::sync::Arc<dyn HttpTransport>, String> {
        Err("HTTP support is disabled (enable the `http` feature)".into())
    }

    /// Loads a dimension taxonomy from an entrypoint URL or local path.
    ///
    /// # Errors
    ///
    /// Returns an error if the taxonomy cannot be loaded or parsed, or if it
    /// needs a remote document that the offline policy or a build without the
    /// `http` feature does not allow.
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
            &xml_util::entrypoint_location(entrypoint),
            &NamespaceRule::Any,
            1,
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
        depth: usize,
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
        if depth > MAX_IMPORT_DEPTH {
            let location = if xml_util::has_uri_scheme(path) {
                scrub_url_from_message(path, path)
            } else {
                path.to_string()
            };
            return Err(TaxonomyLoaderError::InvalidSchemaRef(format!(
                "import chain is longer than {MAX_IMPORT_DEPTH} schemas at {location}"
            )));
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
                depth + 1,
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
            self.add_document(linkbase_ref, linkbase, depth, taxonomy, definition_sources)?;
        }
        self.add_document(
            path.to_string(),
            content,
            depth,
            taxonomy,
            definition_sources,
        )?;

        self.loaded_schemas.borrow_mut().insert(path.to_string());

        Ok(())
    }

    /// Records a document of the DTS and, if it holds definition links, loads
    /// the schemas their locators point to. `depth` is that of the schema that
    /// holds or references the document.
    fn add_document(
        &self,
        path: String,
        content: String,
        depth: usize,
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
                depth + 1,
                taxonomy,
                definition_sources,
            )?;
        }
        Ok(())
    }

    fn fetch_content(&self, path: &str) -> Result<String, TaxonomyLoaderError> {
        // `fetch_url` refuses every scheme except http and https.
        if xml_util::has_uri_scheme(path) {
            self.fetch_url(path)
        } else {
            self.fetch_file(path)
        }
    }

    fn fetch_url(&self, url: &str) -> Result<String, TaxonomyLoaderError> {
        // Validate URL format
        let parsed_url: url::Url = url.parse()?;

        validate_remote_url(&parsed_url)?;

        let safe_url = redacted_url(&parsed_url);
        let cache_path = self
            .cache_dir
            .as_ref()
            .map(|cache_dir| Self::url_to_cache_path(url, cache_dir));

        // Check cache first
        if let Some(cache_path) = &cache_path
            && cache_path.exists()
        {
            let cache_error =
                |e| TaxonomyLoaderError::Io(cache_path.to_string_lossy().to_string(), e);
            let content = std::fs::read_to_string(cache_path).map_err(cache_error)?;
            xml_util::check_document_root(&content).map_err(|e| {
                cache_error(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!(
                        "cached copy of {safe_url} is damaged: {e}; \
                         delete this file to fetch the document again"
                    ),
                ))
            })?;
            self.cache_hits.borrow_mut().insert(url.to_string());
            return Ok(content);
        }

        // Deterministic offline content (acceptance-test seam): used only
        // after a cache miss, written to the cache, and never recorded as
        // a hit. The normal HTTP path serves all other URLs.
        let offline_content = self
            .offline_contents
            .as_ref()
            .and_then(|contents| contents.get(url));
        let content = match offline_content {
            Some(content) => content.clone(),
            None => self.download(url, &parsed_url)?,
        };

        // A server can answer 200 with a login or error page. Caching it would
        // make every later load fail, because cache entries are never refetched.
        xml_util::check_document_root(&content).map_err(|e| {
            TaxonomyLoaderError::HttpError(
                safe_url.clone(),
                format!("response is not a taxonomy document: {e}"),
            )
        })?;

        if let Some(cache_path) = &cache_path
            && let Err(e) = Self::write_to_cache(&content, cache_path)
        {
            // Non-fatal: this load is complete, but the next one must fetch.
            self.cache_write_errors
                .borrow_mut()
                .insert(safe_url, format!("{}: {e}", cache_path.display()));
        }

        Ok(content)
    }

    /// Fetches a validated remote URL, subject to the network policy.
    fn download(&self, url: &str, parsed_url: &url::Url) -> Result<String, TaxonomyLoaderError> {
        let safe_url = redacted_url(parsed_url);

        // Offline and feature checks run before any network DNS preflight, so
        // a build without HTTP support never resolves an uncached remote URL.
        if self.offline {
            return Err(TaxonomyLoaderError::HttpError(
                safe_url,
                "network access disabled by the offline policy".into(),
            ));
        }
        let transport =
            if let Some(transport) = self.http_transport.as_ref().or(self.http_client.get()) {
                transport
            } else {
                let client = Self::build_http_transport()
                    .map_err(|e| TaxonomyLoaderError::HttpError(safe_url.clone(), e))?;
                self.http_client.get_or_init(|| client)
            };

        // Network stage: DNS is resolved only when a fetch is actually needed.
        // An explicitly injected transport is the trust boundary (test doubles
        // and embedders), so the built-client preflight does not run for it.
        if self.http_transport.is_none() {
            validate_remote_url_dns(parsed_url)?;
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

        String::from_utf8(response.body).map_err(|e| {
            TaxonomyLoaderError::HttpError(safe_url.clone(), format!("invalid UTF-8: {e}"))
        })
    }

    /// Stores a document so that readers see all of it or none of it: an
    /// interrupted write leaves only a temporary file that is never read.
    fn write_to_cache(content: &str, cache_path: &Path) -> Result<(), std::io::Error> {
        let directory = cache_path.parent().unwrap_or(Path::new(""));
        std::fs::create_dir_all(directory)?;
        let mut builder = tempfile::Builder::new();
        builder.prefix(".taxonomy-").suffix(".tmp");
        // Caches can be shared: apply the umask, not the private 0600 default.
        #[cfg(unix)]
        builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
        let mut file = builder.tempfile_in(directory)?;
        file.write_all(content.as_bytes())?;
        match file.persist(cache_path) {
            // Windows refuses to replace an entry that is open elsewhere. It
            // is complete, because a concurrent loader stored it this way too.
            Err(_) if cache_path.is_file() => Ok(()),
            result => result.map(drop).map_err(|e| e.error),
        }
    }

    fn fetch_file(&self, path: &str) -> Result<String, TaxonomyLoaderError> {
        if let Some(root) = &self.local_root
            && Path::new(path).parent() != Some(root)
        {
            return Err(TaxonomyLoaderError::InvalidSchemaRef(format!(
                "local reference is outside the permitted directory: {path}"
            )));
        }
        let io_error = |e| TaxonomyLoaderError::Io(path.to_string(), e);
        // Checked before opening: opening a pipe or device can block.
        let metadata = std::fs::metadata(path).map_err(io_error)?;
        if !metadata.is_file() {
            return Err(io_error(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a regular file",
            )));
        }
        if metadata.len() > MAX_LOCAL_BYTES {
            return Err(io_error(std::io::Error::new(
                std::io::ErrorKind::FileTooLarge,
                format!("file exceeds {MAX_LOCAL_BYTES} byte limit"),
            )));
        }
        std::fs::read_to_string(path).map_err(io_error)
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
    use anyhow::Context as _;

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
                .map_err(|_| "request log poisoned".to_owned())?
                .push(url.to_string());
            self.response.clone()
        }
    }

    fn loader_with_transport(transport: std::sync::Arc<TestTransport>) -> TaxonomyLoader {
        TaxonomyLoader {
            http_transport: Some(transport),
            ..TaxonomyLoader::new()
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
            "http://[64:ff9b::a9fe:a9fe]/schema.xsd",
            "http://[2002:7f00:1::]/schema.xsd",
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
    fn ipv6_addresses_are_public_only_when_globally_routable() -> anyhow::Result<()> {
        for (address, public) in [
            ("2606:4700:4700::1111", true),
            ("2001:4860:4860::8888", true),
            ("3ffe::1", true),
            // Forms that embed an IPv4 address follow that address.
            ("::ffff:8.8.8.8", true),
            ("::ffff:10.0.0.1", false),
            ("64:ff9b::8.8.8.8", true), // DNS64 answer for a public host
            ("64:ff9b::169.254.169.254", false),
            ("2002:808:808::1", true),
            ("2002:a00:1::1", false),
            // Never globally routable.
            ("::1", false),
            ("::", false),
            ("::8.8.8.8", false),
            ("::7f00:1", false),
            ("64:ff9b:1::808:808", false),
            ("100::1", false),
            ("2001::1", false),
            ("2001:2::1", false),
            ("3fff::1", false),
            ("5f00::1", false),
            ("fd00::1", false),
            ("fe80::1", false),
            ("ff02::1", false),
        ] {
            let ip = address.parse().context(address)?;
            anyhow::ensure!(is_non_public_ip(ip) != public, "{address}");
        }

        Ok(())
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
    fn test_cache_hit_tracking_records_a_successful_cache_read() -> anyhow::Result<()> {
        let cache_dir = tempfile::tempdir().context("temp cache dir")?;
        let url = "https://example.com/schema.xsd";
        let cache_path = TaxonomyLoader::url_to_cache_path(url, cache_dir.path());
        TaxonomyLoader::write_to_cache(MINIMAL_SCHEMA, &cache_path).context("seed cache")?;

        let loader = TaxonomyLoader::with_cache_dir(cache_dir.path());
        anyhow::ensure!(loader.fetch_url(url).context("cache read")? == MINIMAL_SCHEMA);
        anyhow::ensure!(loader.cache_hits().contains(url));

        Ok(())
    }

    #[test]
    fn test_cache_miss_writes_offline_content_without_recording_a_hit() -> anyhow::Result<()> {
        let cache_dir = tempfile::tempdir().context("temp cache dir")?;
        let url = "https://example.com/schema.xsd";
        let loader = TaxonomyLoader::with_cache_dir_and_offline_content(
            cache_dir.path(),
            url,
            MINIMAL_SCHEMA,
        );

        let content = loader.fetch_url(url).context("offline content")?;
        anyhow::ensure!(content == MINIMAL_SCHEMA);
        anyhow::ensure!(
            loader.cache_hits().is_empty(),
            "cache miss must not be recorded as a hit"
        );

        let cache_path = TaxonomyLoader::url_to_cache_path(url, cache_dir.path());
        anyhow::ensure!(
            cache_path.is_file(),
            "cache miss did not write a cache file"
        );
        anyhow::ensure!(
            std::fs::read_to_string(cache_path).context("read cache file")? == MINIMAL_SCHEMA
        );

        Ok(())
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
    fn loads_shared_dimension_fixture_with_linkbase() -> anyhow::Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/synthetic/taxonomy/standard-location-01/schema.xsd");
        let taxonomy = TaxonomyLoader::new()
            .load(path.to_string_lossy().as_ref())
            .context("load shared fixture")?;

        anyhow::ensure!(
            taxonomy
                .dimension_domains
                .get("{http://example.com/demo}ScenarioAxis")
                .map(String::as_str)
                == Some("{http://example.com/demo}ScenarioDomain")
        );
        let domain = taxonomy
            .domains
            .get("{http://example.com/demo}ScenarioDomain")
            .context("domain")?;
        anyhow::ensure!(
            domain
                .members
                .contains_key("{http://example.com/demo}ScenarioActualMember")
        );
        anyhow::ensure!(
            domain
                .members
                .contains_key("{http://example.com/demo}ScenarioForecastMember")
        );

        // The Actual -> Child arc extends the same domain and records the
        // parent link instead of creating a parentless sibling domain.
        let child = domain
            .members
            .get("{http://example.com/demo}ScenarioActualChildMember")
            .context("child member")?;
        anyhow::ensure!(
            child.parent.as_deref() == Some("{http://example.com/demo}ScenarioActualMember"),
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
        anyhow::ensure!(hosts == 1, "a member belongs to exactly one domain");

        Ok(())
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
    fn linkbase_joins_default_namespace_schema_by_element_id_index() -> anyhow::Result<()> {
        let fixture_dir = tempfile::tempdir().context("temp fixture dir")?;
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
        .context("write schema")?;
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
        .context("write linkbase")?;

        let taxonomy = TaxonomyLoader::new()
            .load(&schema.to_string_lossy())
            .context("load default-namespace taxonomy")?;
        let axis = "{http://example.com/default-ns}Axis";
        let domain_key = "{http://example.com/default-ns}Domain";
        let member_key = "{http://example.com/default-ns}Member";
        anyhow::ensure!(taxonomy.dimensions.contains_key(axis));
        anyhow::ensure!(
            taxonomy
                .hypercubes
                .contains_key("{http://example.com/default-ns}Table")
        );
        anyhow::ensure!(
            taxonomy.dimension_domains.get(axis).map(String::as_str) == Some(domain_key)
        );
        let domain = taxonomy
            .domains
            .get(domain_key)
            .context("domain joined by id index")?;
        anyhow::ensure!(domain.members.contains_key(member_key));

        Ok(())
    }

    #[test]
    fn linkbase_locator_id_resolves_when_linkbase_uses_a_different_prefix() -> anyhow::Result<()> {
        let fixture_dir = tempfile::tempdir().context("temp fixture dir")?;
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
        .context("write schema")?;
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
        .context("write linkbase")?;

        let taxonomy = TaxonomyLoader::new()
            .load(&schema.to_string_lossy())
            .context("load prefix-mismatch taxonomy")?;
        let axis = "{http://example.com/prefix-mismatch}Axis";
        let domain = "{http://example.com/prefix-mismatch}Domain";
        anyhow::ensure!(taxonomy.dimensions.contains_key(axis));
        anyhow::ensure!(taxonomy.dimension_domains.get(axis).map(String::as_str) == Some(domain));
        anyhow::ensure!(taxonomy.domains.contains_key(domain));

        Ok(())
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
    async fn resolver_fast_lookup_returns_addresses() -> anyhow::Result<()> {
        let expected = public_test_addr();
        let _guard = ResolverOverrideGuard::install(move |host, port| {
            if host != "example.com" || port != 443 {
                return Err(std::io::Error::other("wrong test endpoint"));
            }
            Ok(vec![expected])
        });

        let sync_outcome = resolve_blocking("example.com", 443, Duration::from_secs(1))
            .context("fast sync lookup")?;
        anyhow::ensure!(sync_outcome == vec![expected]);

        let async_outcome = resolve_async("example.com", 443, Duration::from_secs(1))
            .await
            .context("fast async lookup")?;
        anyhow::ensure!(async_outcome == vec![expected]);

        Ok(())
    }

    #[tokio::test(flavor = "current_thread")]
    async fn resolver_slow_lookup_times_out_within_deadline() -> anyhow::Result<()> {
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let _guard = ResolverOverrideGuard::install(move |_, _| {
            std::thread::sleep(Duration::from_millis(500));
            let _ = done_tx.send(());
            Ok(vec![public_test_addr()])
        });

        let started = std::time::Instant::now();
        let error = resolve_blocking("slow.example", 443, Duration::from_millis(40))
            .err()
            .context("slow sync lookup must time out")?;
        anyhow::ensure!(error.kind() == std::io::ErrorKind::TimedOut);
        anyhow::ensure!(started.elapsed() < Duration::from_millis(300));

        let started = std::time::Instant::now();
        let error = resolve_async("slow.example", 443, Duration::from_millis(40))
            .await
            .err()
            .context("slow async lookup must time out")?;
        anyhow::ensure!(error.kind() == std::io::ErrorKind::TimedOut);
        anyhow::ensure!(started.elapsed() < Duration::from_millis(300));

        done_rx
            .recv_timeout(Duration::from_secs(2))
            .context("sync worker finished")?;
        done_rx
            .recv_timeout(Duration::from_secs(2))
            .context("async worker finished")?;

        Ok(())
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

    #[test]
    fn only_taxonomy_documents_are_cached() -> anyhow::Result<()> {
        let cache = tempfile::tempdir().context("temp cache dir")?;
        let loader = |body: &str| TaxonomyLoader {
            cache_dir: Some(cache.path().to_path_buf()),
            ..loader_with_transport(std::sync::Arc::new(TestTransport::success(body)))
        };
        for body in [
            "",
            "Too many requests",
            r#"<html xmlns="http://www.w3.org/1999/xhtml"/>"#,
            MINIMAL_SCHEMA
                .get(..MINIMAL_SCHEMA.len() / 2)
                .context("half schema")?,
        ] {
            let error = loader(body)
                .load(TEST_URL)
                .err()
                .context("not a taxonomy")?;
            anyhow::ensure!(
                matches!(&error, TaxonomyLoaderError::HttpError(url, message)
                    if url == TEST_URL && message.contains("not a taxonomy document")),
                "{body:?}: {error}"
            );
            anyhow::ensure!(
                std::fs::read_dir(cache.path())
                    .context("cache dir")?
                    .count()
                    == 0,
                "{body:?} must not be cached"
            );
        }

        let linkbase = r#"<l:linkbase xmlns:l="http://www.xbrl.org/2003/linkbase"/>"#;
        for body in [linkbase, MINIMAL_SCHEMA] {
            let url = format!("https://example.com/{}", body.len());
            loader(body).fetch_url(&url).context("taxonomy document")?;
            let offline = TaxonomyLoader::offline_with_cache_dir(cache.path());
            anyhow::ensure!(offline.fetch_url(&url).context("cached")? == body);
        }
        anyhow::ensure!(
            std::fs::read_dir(cache.path())
                .context("cache dir")?
                .count()
                == 2,
            "no temporary file may remain"
        );

        Ok(())
    }

    #[test]
    fn damaged_cache_entry_error_names_the_url_and_the_file() -> anyhow::Result<()> {
        let cache = tempfile::tempdir().context("temp cache dir")?;
        let url = "https://example.com/imported.xsd?token=secret";
        let cache_path = TaxonomyLoader::url_to_cache_path(url, cache.path());
        let dir = tempfile::tempdir().context("temp dir")?;
        let entrypoint = dir.path().join("root.xsd");
        write_schema(&entrypoint, &include(url))?;
        for damaged in [
            "",
            MINIMAL_SCHEMA.get(..100).context("truncated schema")?,
            "<html/>",
        ] {
            std::fs::write(&cache_path, damaged).context("damage cache entry")?;
            let loader = TaxonomyLoader::offline_with_cache_dir(cache.path());
            let message = loader
                .load(&entrypoint.to_string_lossy())
                .err()
                .context("damaged entry")?
                .to_string();
            anyhow::ensure!(
                message.contains("cached copy of https://example.com/imported.xsd is damaged"),
                "{message}"
            );
            anyhow::ensure!(
                message.contains(&*cache_path.to_string_lossy()),
                "{message}"
            );
            anyhow::ensure!(!message.contains("secret"), "{message}");
            anyhow::ensure!(loader.cache_hits().is_empty());
        }

        Ok(())
    }

    #[test]
    fn cache_entries_are_replaced_whole() -> anyhow::Result<()> {
        // A hard link to the entry sees an in-place write but not a rename.
        let cache = tempfile::tempdir().context("temp cache dir")?;
        let entry = cache.path().join("entry.taxonomy");
        let witness = cache.path().join("witness");
        std::fs::write(&entry, "old").context("seed entry")?;
        std::fs::hard_link(&entry, &witness).context("link entry")?;

        TaxonomyLoader::write_to_cache("new", &entry).context("replace entry")?;
        anyhow::ensure!(std::fs::read_to_string(&entry).context("entry")? == "new");
        anyhow::ensure!(std::fs::read_to_string(&witness).context("witness")? == "old");

        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn cache_entries_have_the_permissions_of_ordinary_files() -> anyhow::Result<()> {
        use std::os::unix::fs::PermissionsExt as _;
        let cache = tempfile::tempdir().context("temp cache dir")?;
        let ordinary = cache.path().join("ordinary");
        let entry = cache.path().join("entry.taxonomy");
        std::fs::write(&ordinary, "").context("ordinary file")?;
        TaxonomyLoader::write_to_cache("", &entry).context("entry")?;
        let cached = entry.metadata().context("cache entry metadata")?;
        let regular = ordinary.metadata().context("ordinary file metadata")?;
        anyhow::ensure!(cached.permissions().mode() == regular.permissions().mode());

        Ok(())
    }

    #[test]
    fn cache_write_failure_is_reported_to_the_caller() -> anyhow::Result<()> {
        let dir = tempfile::tempdir().context("temp dir")?;
        let not_a_directory = dir.path().join("file");
        std::fs::write(&not_a_directory, "").context("blocking file")?;
        let url = format!("{TEST_URL}?token=secret");
        let loader = TaxonomyLoader::with_cache_dir_and_offline_content(
            &not_a_directory,
            &url,
            MINIMAL_SCHEMA,
        );
        loader.load(&url).context("the load itself is complete")?;
        let errors = loader.cache_write_errors();
        anyhow::ensure!(errors.keys().collect::<Vec<_>>() == [TEST_URL]);
        anyhow::ensure!(!format!("{errors:?}").contains("secret"), "{errors:?}");

        Ok(())
    }

    #[test]
    fn errors_never_echo_url_credentials_or_queries() -> anyhow::Result<()> {
        for url in [
            "HTTPS://user:secret@example.com/x.xsd",
            " https://user:secret@example.com/x.xsd ",
            "Ftp://user:secret@example.com/x.xsd",
            "HTTPS://example.com/x.xsd?token=secret",
            "HTTPS://user:secret@example.com:bad/x.xsd",
        ] {
            let error = TaxonomyLoader::offline().load(url).err().context(url)?;
            anyhow::ensure!(!error.to_string().contains("secret"), "{url}: {error}");
            anyhow::ensure!(
                !matches!(error, TaxonomyLoaderError::Io(..)),
                "{url} is not a local path: {error}"
            );
        }

        for (url, shown) in [
            (
                "https://example.com/x.xsd?token=secret",
                "https://example.com/x.xsd",
            ),
            ("https://user:secret@example.com:bad/x.xsd", "<invalid url>"),
        ] {
            let error = TaxonomyLoader::offline()
                .load_schema_recursive(
                    url,
                    &NamespaceRule::Any,
                    MAX_IMPORT_DEPTH + 1,
                    &mut DimensionTaxonomy::new(),
                    &mut Vec::new(),
                )
                .err()
                .context("over the depth limit")?
                .to_string();
            anyhow::ensure!(error.ends_with(shown), "{error}");
        }

        Ok(())
    }

    #[test]
    fn dns_failure_is_not_an_unsupported_url() -> anyhow::Result<()> {
        let _guard = ResolverOverrideGuard::install(|host, _| match host {
            "private.example" => Ok(vec![
                public_test_addr(),
                std::net::SocketAddr::from(([10, 0, 0, 1], 443)),
            ]),
            "public.example" => Ok(vec![public_test_addr()]),
            _ => Err(std::io::Error::other("no such host")),
        });
        let check = |url: &str| validate_remote_url_dns(&url.parse()?);

        check("https://public.example/x.xsd").context("public address")?;
        anyhow::ensure!(matches!(
            check("https://private.example/x.xsd"),
            Err(TaxonomyLoaderError::UnsupportedUrl(_))
        ));
        let error = check("https://missing.example/x.xsd?token=secret")
            .err()
            .context("no address")?;
        anyhow::ensure!(
            matches!(&error, TaxonomyLoaderError::HttpError(url, message)
                if url == "https://missing.example/x.xsd"
                    && message == "DNS resolution failed: no such host"),
            "{error}"
        );

        Ok(())
    }

    #[cfg(feature = "http")]
    #[test]
    fn dns_failure_at_connect_time_is_named() -> anyhow::Result<()> {
        // Fetched without the loader, whose preflight would fail first.
        let _guard = ResolverOverrideGuard::install(|_, _| Err(std::io::Error::other("no host")));
        let error = TaxonomyLoader::build_http_transport()
            .map_err(anyhow::Error::msg)
            .context("client")?
            .fetch("https://missing.example/x.xsd?token=secret")
            .err()
            .context("no address")?;
        anyhow::ensure!(error.contains("DNS resolution failed"), "{error}");
        anyhow::ensure!(!error.contains("secret"), "{error}");

        Ok(())
    }

    #[tokio::test]
    async fn loaders_can_be_created_and_used_offline_in_async_code() -> anyhow::Result<()> {
        let cache = tempfile::tempdir().context("temp cache dir")?;
        let loader = TaxonomyLoader::with_cache_dir_and_offline_content(
            cache.path(),
            TEST_URL,
            MINIMAL_SCHEMA,
        );
        loader.load(TEST_URL).context("offline content")?;
        drop(loader);
        drop(TaxonomyLoader::with_cache_dir(cache.path()));

        let loader = TaxonomyLoader::offline_with_cache_dir(cache.path());
        loader.load(TEST_URL).context("cached document")?;
        anyhow::ensure!(loader.load("https://example.com/missing.xsd").is_err());

        Ok(())
    }

    #[test]
    fn allowlist_matches_exact_host_names() -> anyhow::Result<()> {
        let url = url::Url::parse("https://example.com/x.xsd").context("url")?;
        let allowed = |host: &str, configured: Option<&str>| {
            validate_allowlist_value(&url, host, configured).is_ok()
        };
        let list = Some(" XBRL.org , xbrl.sec.gov,,other.example:8443");
        for host in ["xbrl.org", "Xbrl.Sec.Gov"] {
            anyhow::ensure!(allowed(host, list), "{host}");
        }
        for host in ["evil-xbrl.org", "www.xbrl.org", "org", "other.example", ""] {
            anyhow::ensure!(!allowed(host, list), "{host}");
        }
        for unset in [None, Some(""), Some(" "), Some(",")] {
            anyhow::ensure!(allowed("any.example", unset), "{unset:?}");
        }

        Ok(())
    }

    /// Writes a schema without a target namespace, holding `body`.
    fn write_schema(path: &Path, body: &str) -> anyhow::Result<()> {
        std::fs::create_dir_all(path.parent().context("schema directory")?)
            .context("create dir")?;
        std::fs::write(
            path,
            format!(
                r#"<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"
                    xmlns:link="http://www.xbrl.org/2003/linkbase"
                    xmlns:xlink="http://www.w3.org/1999/xlink">{body}</xsd:schema>"#
            ),
        )
        .context("write schema")?;

        Ok(())
    }

    fn include(location: &str) -> String {
        format!(r#"<xsd:include schemaLocation="{location}"/>"#)
    }

    #[test]
    fn circular_references_through_parent_directories_load_each_schema_once() -> anyhow::Result<()>
    {
        let dir = tempfile::tempdir().context("temp dir")?;
        write_schema(
            &dir.path().join("a/a.xsd"),
            &(include("../b/b.xsd") + &include("z/../a.xsd")),
        )?;
        write_schema(&dir.path().join("b/b.xsd"), &include("../a/a.xsd"))?;

        let loader = TaxonomyLoader::offline();
        loader
            .load(&dir.path().join("b/../a/./a.xsd").to_string_lossy())
            .context("circular includes are legal")?;
        let schemas = loader.loaded_schemas();
        anyhow::ensure!(schemas.len() == 2, "{schemas:?}");
        anyhow::ensure!(
            schemas.iter().all(|path| !path.contains("..")),
            "{schemas:?}"
        );

        Ok(())
    }

    #[test]
    fn over_long_import_chain_is_an_error() -> anyhow::Result<()> {
        let dir = tempfile::tempdir().context("temp dir")?;
        for index in 1..=MAX_IMPORT_DEPTH {
            write_schema(
                &dir.path().join(format!("{index}.xsd")),
                &include(&format!("{}.xsd", index + 1)),
            )?;
        }
        let last = dir.path().join(format!("{}.xsd", MAX_IMPORT_DEPTH + 1));
        write_schema(&last, "")?;
        let load = |first: &str| -> anyhow::Result<Result<_, TaxonomyLoaderError>> {
            let entrypoint = dir.path().join(first).to_string_lossy().into_owned();
            // Smaller than the 1 MiB main thread stack on Windows.
            std::thread::Builder::new()
                .stack_size(768 * 1024)
                .spawn(move || TaxonomyLoader::offline().load(&entrypoint))
                .context("spawn loader")?
                .join()
                .map_err(|_| anyhow::anyhow!("the depth limit must precede stack exhaustion"))
        };

        let error = load("1.xsd")?.err().context("chain over the limit")?;
        anyhow::ensure!(
            matches!(&error, TaxonomyLoaderError::InvalidSchemaRef(message)
                if message.contains("import chain is longer")),
            "{error}"
        );
        load("2.xsd")?.context("chain at the limit")?;

        Ok(())
    }

    #[test]
    fn equivalent_reference_spellings_share_one_cache_entry() -> anyhow::Result<()> {
        let cache = tempfile::tempdir().context("temp cache dir")?;
        for (url, schema_location) in [
            ("https://example.com/t/entry.xsd", "../elts/e.xsd"),
            ("https://example.com/elts/e.xsd", "/t/entry.xsd"),
        ] {
            write_schema(
                &TaxonomyLoader::url_to_cache_path(url, cache.path()),
                &include(schema_location),
            )?;
        }
        let dir = tempfile::tempdir().context("temp dir")?;
        let entrypoint = dir.path().join("root.xsd");
        write_schema(
            &entrypoint,
            &include("HTTPS://Example.com:443/x/../t/entry.xsd#id"),
        )?;

        let loader = TaxonomyLoader::offline_with_cache_dir(cache.path());
        loader
            .load(&entrypoint.to_string_lossy())
            .context("every spelling resolves from the cache")?;
        anyhow::ensure!(
            loader.cache_hits()
                == HashSet::from([
                    "https://example.com/t/entry.xsd".to_string(),
                    "https://example.com/elts/e.xsd".to_string(),
                ])
        );

        Ok(())
    }

    #[test]
    fn percent_encoded_local_reference_opens_the_decoded_file() -> anyhow::Result<()> {
        let dir = tempfile::tempdir().context("temp dir")?;
        let entrypoint = dir.path().join("root.xsd");
        write_schema(&entrypoint, &include("my%20ext.xsd"))?;
        write_schema(&dir.path().join("my ext.xsd"), "")?;
        TaxonomyLoader::offline()
            .load(&entrypoint.to_string_lossy())
            .context("schemaLocation is a URI")?;

        Ok(())
    }

    #[test]
    fn references_to_other_hosts_are_refused_without_opening_them() -> anyhow::Result<()> {
        // `localhost` and the device namespace reach an existing local file on
        // Windows, so only a policy refusal can make these loads fail there.
        let dir = tempfile::tempdir().context("temp dir")?;
        let target = dir.path().join("target.xsd");
        write_schema(&target, "")?;
        let target = target.to_string_lossy().replace('\\', "/");
        for reference in [
            "//localhost/share/x.xsd".to_string(),
            r"\\localhost\share\x.xsd".to_string(),
            format!("//?/{target}"),
            format!(r"\\.\{target}"),
            r"\??\UNC\localhost\share\x.xsd".to_string(),
            r"\.\??\UNC\localhost\share\x.xsd".to_string(),
            format!(r"\??\{}", target.replace('/', r"\")),
        ] {
            // An entrypoint without a directory part has an empty base.
            let resolved = xml_util::resolve_path("", &reference);
            let error = TaxonomyLoader::offline()
                .fetch_content(&resolved)
                .err()
                .context("network path must be refused")?;
            anyhow::ensure!(
                matches!(&error, TaxonomyLoaderError::UnsupportedUrl(url)
                    if url.starts_with("file://")),
                "{reference}: {error}"
            );
        }

        Ok(())
    }

    #[test]
    fn local_root_confines_every_kind_of_local_reference() -> anyhow::Result<()> {
        let dir = tempfile::tempdir().context("temp dir")?;
        let root = dir.path().join("filing");
        write_schema(&dir.path().join("out.xsd"), "")?;
        std::fs::write(
            dir.path().join("out_def.xml"),
            r#"<linkbase xmlns="http://www.xbrl.org/2003/linkbase"/>"#,
        )
        .context("write linkbase")?;
        write_schema(&root.join("sub/in.xsd"), "")?;
        write_schema(&root.join("sibling.xsd"), "")?;
        let entrypoint = root.join("entry.xsd");
        let load = |body: &str| -> anyhow::Result<Result<_, TaxonomyLoaderError>> {
            write_schema(&entrypoint, body)?;
            let entrypoint = entrypoint.to_string_lossy();
            // The references are only invalid because of the root.
            TaxonomyLoader::offline()
                .load(&entrypoint)
                .context("unconfined load")?;
            Ok(TaxonomyLoader::offline()
                .with_local_root(root.join("sub/.."))
                .load(&entrypoint))
        };

        load(&include("./sibling.xsd"))?.context("flat sibling")?;
        for body in [
            include("../out.xsd"),
            include("%2e%2e/out.xsd"),
            include("sub/in.xsd"),
            r#"<xsd:import schemaLocation="..\out.xsd"/>"#.to_string(),
            r#"<link:linkbaseRef xlink:href="../out_def.xml"/>"#.to_string(),
            r#"<link:linkbase><link:definitionLink>
                <link:loc xlink:label="out" xlink:href="../out.xsd#id"/>
            </link:definitionLink></link:linkbase>"#
                .to_string(),
        ] {
            let error = load(&body)?.err().with_context(|| body.clone())?;
            anyhow::ensure!(
                matches!(&error, TaxonomyLoaderError::InvalidSchemaRef(message)
                    if message.contains("outside the permitted directory")),
                "{body}: {error}"
            );
        }

        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn entrypoint_path_follows_symlinks_before_parent_directories() -> anyhow::Result<()> {
        let dir = tempfile::tempdir().context("temp dir")?;
        write_schema(&dir.path().join("tax/2026/x.xsd"), "")?;
        write_schema(
            &dir.path().join("tax/common/entry.xsd"),
            &include("../2026/x.xsd"),
        )?;
        // Lexical removal of `current/..` would open this file instead.
        write_schema(&dir.path().join("common/entry.xsd"), &include("no.xsd"))?;
        std::os::unix::fs::symlink("tax/2026", dir.path().join("current")).context("symlink")?;
        let common = dir.path().join("current/../common");
        let entrypoint = common.join("entry.xsd").to_string_lossy().into_owned();

        TaxonomyLoader::offline()
            .load(&entrypoint)
            .context("the file that the path names")?;
        let error = TaxonomyLoader::offline()
            .with_local_root(&common)
            .load(&entrypoint)
            .err()
            .context("only the reference is outside the root")?;
        anyhow::ensure!(
            matches!(&error, TaxonomyLoaderError::InvalidSchemaRef(message)
                if message.ends_with("tax/2026/x.xsd")),
            "{error}"
        );

        Ok(())
    }

    #[test]
    fn local_documents_must_be_regular_files_of_bounded_size() -> anyhow::Result<()> {
        let dir = tempfile::tempdir().context("temp dir")?;
        let oversized = dir.path().join("oversized.xsd");
        std::fs::File::create(&oversized)
            .and_then(|file| file.set_len(MAX_LOCAL_BYTES + 1))
            .context("sparse file")?;
        for (path, expected) in [
            (dir.path(), "not a regular file"),
            (oversized.as_path(), "byte limit"),
        ] {
            let error = TaxonomyLoader::offline()
                .load(&path.to_string_lossy())
                .err()
                .context("must be refused")?;
            anyhow::ensure!(error.to_string().contains(expected), "{error}");
        }

        Ok(())
    }

    /// Tests of the client that `build_http_transport` configures. macOS has no
    /// 127.0.0.2 by default, so they cannot run there.
    #[cfg(all(feature = "http", not(target_os = "macos")))]
    mod http_client {
        use super::*;
        use std::io::Read as _;
        use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
        use std::sync::Arc;

        const PRIVATE_IP: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

        struct Server {
            address: SocketAddr,
            /// The target of each request, in order of arrival.
            requests: Arc<Mutex<Vec<String>>>,
        }

        impl Server {
            /// Answers each request with the bytes `respond` returns for its
            /// target, then closes the connection.
            fn start(
                ip: IpAddr,
                respond: impl Fn(&str) -> Vec<u8> + Send + 'static,
            ) -> anyhow::Result<Self> {
                let listener = TcpListener::bind((ip, 0)).context("bind test server")?;
                let address = listener.local_addr().context("server address")?;
                let requests = Arc::new(Mutex::new(Vec::new()));
                let log = Arc::clone(&requests);
                std::thread::spawn(move || {
                    for stream in listener.incoming() {
                        let Ok(mut stream) = stream else { break };
                        let mut head = Vec::new();
                        let mut byte = [0];
                        while !head.ends_with(b"\r\n\r\n")
                            && stream.read(&mut byte).unwrap_or(0) == 1
                        {
                            let [next] = byte;
                            head.push(next);
                        }
                        let head = String::from_utf8_lossy(&head);
                        let target = head.split(' ').nth(1).unwrap_or_default();
                        let Ok(mut requests) = log.lock() else { break };
                        requests.push(target.to_string());
                        drop(requests);
                        // The client hangs up on a response it refuses.
                        let _ = stream.write_all(&respond(target));
                    }
                });
                Ok(Self { address, requests })
            }

            fn requests(&self) -> anyhow::Result<Vec<String>> {
                Ok(self
                    .requests
                    .lock()
                    .map_err(|_| anyhow::anyhow!("request log poisoned"))?
                    .clone())
            }
        }

        fn ok(body: &str) -> Vec<u8> {
            format!("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{body}").into_bytes()
        }

        fn redirect(location: &str) -> Vec<u8> {
            format!("HTTP/1.1 302 Found\r\nConnection: close\r\nLocation: {location}\r\n\r\n")
                .into_bytes()
        }

        fn fetch(url: &str) -> Result<HttpResponse, String> {
            TaxonomyLoader::build_http_transport()?.fetch(url)
        }

        #[test]
        fn at_most_five_redirects_are_followed() -> anyhow::Result<()> {
            let server = Server::start(TEST_PUBLIC_IP, |target| {
                match target
                    .strip_prefix('/')
                    .and_then(|text| text.parse::<u32>().ok())
                {
                    Some(0) => ok("done"),
                    Some(remaining) => redirect(&format!("/{}", remaining.saturating_sub(1))),
                    None => ok("invalid target"),
                }
            })?;
            let response = fetch(&format!("http://{}/5", server.address))
                .map_err(anyhow::Error::msg)
                .context("five redirects")?;
            anyhow::ensure!(response.body == b"done");

            let error = fetch(&format!("http://{}/6", server.address))
                .err()
                .context("six redirects")?;
            anyhow::ensure!(error.contains("too many redirects"), "{error}");

            Ok(())
        }

        #[test]
        fn redirects_to_refused_urls_are_not_followed() -> anyhow::Result<()> {
            let private = Server::start(PRIVATE_IP, |_| ok("private"))?;
            let port = private.address.port();
            let server = Server::start(TEST_PUBLIC_IP, move |target| match target {
                "/address" => redirect(&format!("http://127.0.0.1:{port}/x")),
                "/name" => redirect(&format!("http://localhost:{port}/x")),
                "/credentials" => redirect("http://user:secret@127.0.0.2/x"),
                other => ok(&format!("unexpected request {other}")),
            })?;
            for target in ["/address", "/name", "/credentials"] {
                let response = fetch(&format!("http://{}{target}", server.address))
                    .map_err(anyhow::Error::msg)
                    .context(target)?;
                anyhow::ensure!(response.status == 302, "{target}");
            }
            anyhow::ensure!(private.requests()? == [""; 0]);
            anyhow::ensure!(server.requests()?.len() == 3);

            Ok(())
        }

        #[test]
        fn names_connect_only_to_their_public_addresses() -> anyhow::Result<()> {
            let _guard = ResolverOverrideGuard::install(|host, port| {
                let private = SocketAddr::new(PRIVATE_IP, port);
                match host {
                    "rebound.example" => Ok(vec![private]),
                    "mixed.example" => Ok(vec![private, SocketAddr::new(TEST_PUBLIC_IP, port)]),
                    _ => Err(std::io::Error::other(format!(
                        "unexpected lookup of {host}"
                    ))),
                }
            });
            let private = Server::start(PRIVATE_IP, |_| ok("private"))?;
            let port = private.address.port();
            let public = Server::start(TEST_PUBLIC_IP, move |target| match target {
                "/redirect" => redirect(&format!("http://rebound.example:{port}/x")),
                _ => ok("public"),
            })?;

            for url in [
                format!("http://rebound.example:{port}/x"),
                format!("http://{}/redirect", public.address),
            ] {
                let error = fetch(&url).err().context("private address")?;
                anyhow::ensure!(
                    error.contains("resolves only to non-public addresses"),
                    "{url}: {error}"
                );
            }
            let response = fetch(&format!("http://mixed.example:{}/x", public.address.port()))
                .map_err(anyhow::Error::msg)
                .context("public address")?;
            anyhow::ensure!(response.body == b"public");
            anyhow::ensure!(private.requests()? == [""; 0]);

            Ok(())
        }

        #[test]
        fn responses_over_ten_mebibytes_are_refused() -> anyhow::Result<()> {
            const LIMIT: usize = 10 * 1024 * 1024;
            let server = Server::start(TEST_PUBLIC_IP, |target| match target {
                // Refused from the header alone: the body never arrives.
                "/declared" => format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                    LIMIT + 1
                )
                .into_bytes(),
                "/undeclared" => ok(&"x".repeat(LIMIT + 1)),
                _ => ok(&"x".repeat(LIMIT)),
            })?;
            for target in ["/declared", "/undeclared"] {
                let error = fetch(&format!("http://{}{target}", server.address))
                    .err()
                    .context("over limit")?;
                anyhow::ensure!(
                    error.contains("exceeds 10485760 byte limit"),
                    "{target}: {error}"
                );
            }
            let response = fetch(&format!("http://{}/limit", server.address))
                .map_err(anyhow::Error::msg)
                .context("at limit")?;
            anyhow::ensure!(response.body.len() == LIMIT);

            Ok(())
        }

        /// Runs itself in a child process, because the settings under test are
        /// environment variables that other tests must not see.
        #[test]
        fn environment_proxies_are_ignored_and_the_allowlist_applies_to_redirects()
        -> anyhow::Result<()> {
            const CHILD: &str = "XBRLKIT_TEST_HTTP_ENVIRONMENT_CHILD";
            if std::env::var_os(CHILD).is_some() {
                let _guard = ResolverOverrideGuard::install(|_, port| {
                    Ok(vec![SocketAddr::new(TEST_PUBLIC_IP, port)])
                });
                let other = Server::start(TEST_PUBLIC_IP, |_| ok("not allowed"))?;
                let location = format!("http://other.example:{}/x", other.address.port());
                let server = Server::start(TEST_PUBLIC_IP, move |target| match target {
                    "/redirect" => redirect(&location),
                    _ => ok("direct"),
                })?;
                let direct = fetch(&format!("http://{}/x", server.address))
                    .map_err(anyhow::Error::msg)
                    .context("direct")?;
                anyhow::ensure!(direct.body == b"direct");
                let stopped = fetch(&format!("http://{}/redirect", server.address))
                    .map_err(anyhow::Error::msg)
                    .context("302")?;
                anyhow::ensure!(stopped.status == 302);
                return Ok(());
            }

            let proxy = Server::start(TEST_PUBLIC_IP, |_| ok("proxied"))?;
            let proxy_url = format!("http://{}", proxy.address);
            let mut child =
                std::process::Command::new(std::env::current_exe().context("test binary")?);
            child
                .args([
                    "--exact",
                    "tests::http_client::environment_proxies_are_ignored_and_the_allowlist_applies_to_redirects",
                ])
                .env(CHILD, "1")
                .env("XBRLKIT_TAXONOMY_ALLOWED_HOSTS", "127.0.0.2")
                .env_remove("NO_PROXY")
                .env_remove("no_proxy")
                .env_remove("REQUEST_METHOD"); // CGI marker: disables HTTP_PROXY
            for name in ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"] {
                child.env(name, &proxy_url);
            }
            let output = child.output().context("run child")?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            anyhow::ensure!(output.status.success(), "{stdout}");
            anyhow::ensure!(stdout.contains("1 passed"), "{stdout}");
            anyhow::ensure!(proxy.requests()? == [""; 0]);

            Ok(())
        }
    }
}
