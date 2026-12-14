//! XBRL taxonomy loader.
//!
//! Loads dimension taxonomies from XSD schema files and definition linkbases.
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

pub use error::TaxonomyLoaderError;

// Re-export taxonomy_dimensions types for CLI and other consumers
pub use taxonomy_dimensions::DimensionTaxonomy;
pub use taxonomy_dimensions::{Dimension, Domain, Hypercube};

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

/// Default timeout for HTTP requests (30 seconds).
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum taxonomy document size accepted from a remote host (10 MiB).
const MAX_REMOTE_BYTES: usize = 10 * 1024 * 1024;

/// Maximum HTTP redirects followed for a taxonomy fetch.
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
#[derive(Debug, Default)]
struct PublicOnlyResolver;

impl reqwest::dns::Resolve for PublicOnlyResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            use std::net::ToSocketAddrs;
            let to_error = |message: String| -> Box<dyn std::error::Error + Send + Sync> {
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    message,
                ))
            };
            let public: Vec<std::net::SocketAddr> = (host.as_str(), 0_u16)
                .to_socket_addrs()
                .map_err(|e| to_error(format!("taxonomy DNS resolution failed for {host}: {e}")))?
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

/// Returns true when DNS resolves `host` to any non-public address.
/// Resolution failure is not a rejection; the HTTP client will surface it.
fn resolves_to_non_public(host: &str, port: u16) -> bool {
    use std::net::ToSocketAddrs;
    (host, port)
        .to_socket_addrs()
        .is_ok_and(|addrs| addrs.into_iter().any(|a| is_non_public_ip(a.ip())))
}

/// Validates a remote taxonomy URL before any network I/O (SSRF guard).
///
/// Only `http`/`https` without credentials are allowed. Literal private or
/// loopback IPs and `localhost` are rejected, as is any host outside the
/// comma-separated `XBRLKIT_TAXONOMY_ALLOWED_HOSTS` allowlist when it is set.
fn validate_remote_url(url: &url::Url) -> Result<(), TaxonomyLoaderError> {
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err(TaxonomyLoaderError::UnsupportedUrl(url.to_string()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(TaxonomyLoaderError::UnsupportedUrl(url.to_string()));
    }
    // Use the parsed host (not host_str) so bracketed IPv6 literals such as
    // [::1] are classified as IPs instead of silently skipping the check.
    // A single trailing dot is stripped so `localhost.` cannot evade it.
    let host_owned: std::net::IpAddr;
    let host: &str = match url.host() {
        Some(url::Host::Ipv4(v4)) => {
            host_owned = std::net::IpAddr::V4(v4);
            if is_non_public_ip(host_owned) {
                return Err(TaxonomyLoaderError::UnsupportedUrl(url.to_string()));
            }
            return validate_allowlist(url, &v4.to_string());
        }
        Some(url::Host::Ipv6(v6)) => {
            host_owned = std::net::IpAddr::V6(v6);
            if is_non_public_ip(host_owned) {
                return Err(TaxonomyLoaderError::UnsupportedUrl(url.to_string()));
            }
            return validate_allowlist(url, &v6.to_string());
        }
        Some(url::Host::Domain(domain)) => domain.trim_end_matches('.'),
        None => return Err(TaxonomyLoaderError::UnsupportedUrl(url.to_string())),
    };
    if host.eq_ignore_ascii_case("localhost")
        || host
            .rsplit('.')
            .next()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("local"))
    {
        return Err(TaxonomyLoaderError::UnsupportedUrl(url.to_string()));
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>()
        && is_non_public_ip(ip)
    {
        return Err(TaxonomyLoaderError::UnsupportedUrl(url.to_string()));
    }
    // DNS pre-flight guard: reject names that currently resolve privately.
    // This is fail-fast defense in depth, not the enforcement point: the
    // HTTP client resolves through `PublicOnlyResolver`, which re-validates
    // at connect time and can never hand a private address to the connector
    // (closes the validation-vs-connect rebinding window). Resolution
    // failure here is not a rejection; the client surfaces it.
    let port = url.port_or_known_default().unwrap_or(443);
    if resolves_to_non_public(host, port) {
        return Err(TaxonomyLoaderError::UnsupportedUrl(url.to_string()));
    }
    validate_allowlist(url, host)
}

fn validate_allowlist(url: &url::Url, host: &str) -> Result<(), TaxonomyLoaderError> {
    if let Ok(allowlist) = std::env::var("XBRLKIT_TAXONOMY_ALLOWED_HOSTS") {
        let allowed: Vec<String> = allowlist
            .split(',')
            .map(|h| h.trim().to_ascii_lowercase())
            .filter(|h| !h.is_empty())
            .collect();
        if !allowed.is_empty() && !allowed.iter().any(|h| h == &host.to_ascii_lowercase()) {
            return Err(TaxonomyLoaderError::UnsupportedUrl(url.to_string()));
        }
    }
    Ok(())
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
    visited: std::cell::RefCell<HashSet<String>>,
    http_client: Option<reqwest::blocking::Client>,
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
            visited: std::cell::RefCell::new(HashSet::new()),
            http_client: None,
        }
    }

    /// Creates a new taxonomy loader with a cache directory.
    #[must_use]
    pub fn with_cache_dir(path: impl Into<std::path::PathBuf>) -> Self {
        let cache_dir = Some(path.into());
        let http_client = Self::build_http_client();
        Self {
            cache_dir,
            visited: std::cell::RefCell::new(HashSet::new()),
            http_client,
        }
    }

    /// Builds the HTTP client with proper configuration.
    fn build_http_client() -> Option<reqwest::blocking::Client> {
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
                if attempt.previous().len() >= MAX_REDIRECTS {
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
    }

    /// Loads a dimension taxonomy from an entrypoint.
    ///
    /// # Errors
    ///
    /// Returns an error if the taxonomy cannot be loaded or parsed.
    pub fn load(&self, entrypoint: &str) -> Result<DimensionTaxonomy, TaxonomyLoaderError> {
        let mut taxonomy = DimensionTaxonomy::new();

        // Load the entrypoint schema
        self.load_schema_recursive(entrypoint, &mut taxonomy)?;

        Ok(taxonomy)
    }

    fn load_schema_recursive(
        &self,
        path: &str,
        taxonomy: &mut DimensionTaxonomy,
    ) -> Result<(), TaxonomyLoaderError> {
        // Prevent circular imports
        if self.visited.borrow().contains(path) {
            return Ok(());
        }
        self.visited.borrow_mut().insert(path.to_string());

        // Read schema content
        let content = self.fetch_content(path)?;

        // Parse schema for dimension elements
        schema::parse_schema(&content, taxonomy)?;

        // Find and load linked linkbases
        let linkbase_refs = linkbase::extract_linkbase_refs(&content, path)?;
        for linkbase_ref in linkbase_refs {
            self.load_linkbase(&linkbase_ref, taxonomy)?;
        }

        // Find and process schema imports/includes
        let import_refs = schema::extract_import_refs(&content, path)?;
        for import_ref in import_refs {
            self.load_schema_recursive(&import_ref, taxonomy)?;
        }

        Ok(())
    }

    fn load_linkbase(
        &self,
        path: &str,
        taxonomy: &mut DimensionTaxonomy,
    ) -> Result<(), TaxonomyLoaderError> {
        let content = self.fetch_content(path)?;
        linkbase::parse_definition_linkbase(&content, taxonomy)?;
        Ok(())
    }

    fn fetch_content(&self, path: &str) -> Result<String, TaxonomyLoaderError> {
        // Check if it's a URL or local path
        if path.starts_with("http://") || path.starts_with("https://") {
            self.fetch_url(path)
        } else {
            TaxonomyLoader::fetch_file(path)
        }
    }

    fn fetch_url(&self, url: &str) -> Result<String, TaxonomyLoaderError> {
        // Validate URL format
        let parsed_url: url::Url = url.parse()?;

        validate_remote_url(&parsed_url)?;

        // Check cache first
        if let Some(ref cache_dir) = self.cache_dir {
            let cache_path = TaxonomyLoader::url_to_cache_path(url, cache_dir);
            if cache_path.exists() {
                return std::fs::read_to_string(&cache_path).map_err(|e| {
                    TaxonomyLoaderError::Io(cache_path.to_string_lossy().to_string(), e)
                });
            }
        }

        // Ensure we have an HTTP client
        let client = if let Some(ref client) = self.http_client {
            client.clone()
        } else {
            Self::build_http_client().ok_or_else(|| {
                TaxonomyLoaderError::HttpError(
                    url.to_string(),
                    "Failed to build HTTP client".into(),
                )
            })?
        };

        // Fetch content via HTTP (blocking)
        let response = client
            .get(url)
            .send()
            .map_err(|e| TaxonomyLoaderError::HttpError(url.to_string(), e.to_string()))?;

        // Check for HTTP errors
        if !response.status().is_success() {
            return Err(TaxonomyLoaderError::HttpError(
                url.to_string(),
                format!("HTTP {}", response.status()),
            ));
        }

        if let Some(len) = response.content_length()
            && len > MAX_REMOTE_BYTES as u64
        {
            return Err(TaxonomyLoaderError::HttpError(
                url.to_string(),
                format!("response exceeds {MAX_REMOTE_BYTES} byte limit"),
            ));
        }
        // The content-length header may be absent or dishonest, and `bytes()`
        // would buffer an unbounded body before the length check below (OOM
        // via chunked streaming). Read through a capped sink instead so the
        // limit is enforced during transfer.
        let content = Self::read_capped_body(response, url, MAX_REMOTE_BYTES)?;
        let content = String::from_utf8(content).map_err(|e| {
            TaxonomyLoaderError::HttpError(url.to_string(), format!("invalid UTF-8: {e}"))
        })?;

        // Write to cache if configured
        if let Some(ref cache_dir) = self.cache_dir {
            let cache_path = TaxonomyLoader::url_to_cache_path(url, cache_dir);
            if let Err(e) = Self::write_to_cache(&content, &cache_path) {
                // Cache write failure is non-fatal, just log it
                eprintln!("Warning: Failed to write cache for {url}: {e}");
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
        match response.copy_to(&mut sink) {
            Err(e) if exceeded.get() => {
                return Err(TaxonomyLoaderError::HttpError(
                    url.to_string(),
                    format!("response exceeds {cap} byte limit"),
                ));
            }
            Err(e) => {
                return Err(TaxonomyLoaderError::HttpError(
                    url.to_string(),
                    e.to_string(),
                ));
            }
            Ok(_) => {}
        }
        if sink.buf.len() > cap {
            return Err(TaxonomyLoaderError::HttpError(
                url.to_string(),
                format!("response exceeds {cap} byte limit"),
            ));
        }
        Ok(sink.buf)
    }

    fn url_to_cache_path(url: &str, cache_dir: &Path) -> std::path::PathBuf {
        // Hash the URL into the filename: the previous sanitizer mapped
        // distinct URLs onto one file (`/a/b` vs `/a_b`), enabling cache
        // poisoning, and left `\` untouched (path traversal on Windows).
        // A hex digest has neither collision nor separator problem.
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        url.hash(&mut hasher);
        cache_dir.join(format!("{:016x}.taxonomy", hasher.finish()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        // Deterministic for the same URL.
        assert_eq!(path_a, TaxonomyLoader::url_to_cache_path(url_a, cache_dir));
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

    fn get_loopback_response(addr: std::net::SocketAddr) -> reqwest::blocking::Response {
        // Plain client with the default resolver: loopback is reachable here
        // because this bypasses `validate_remote_url` (which would reject it).
        reqwest::blocking::Client::new()
            .get(format!("http://{addr}/schema.xsd"))
            .send()
            .expect("loopback request in test")
    }

    #[test]
    fn test_read_capped_body_accepts_small_body() {
        let addr = serve_one_chunked_response(b"hello".to_vec());
        let response = get_loopback_response(addr);
        let body = TaxonomyLoader::read_capped_body(response, "http://test/schema.xsd", 16)
            .expect("small body must pass");
        assert_eq!(body, b"hello");
    }

    #[test]
    fn test_read_capped_body_enforces_limit_during_transfer() {
        // 1 KiB served chunked with no Content-Length; cap is 16 bytes. A
        // post-buffering length check would have to hold the whole body to
        // reject it; the capped sink must fail the transfer instead.
        let addr = serve_one_chunked_response(vec![b'x'; 1024]);
        let response = get_loopback_response(addr);
        let err = TaxonomyLoader::read_capped_body(response, "http://test/schema.xsd", 16)
            .expect_err("over-cap body must fail");
        assert!(
            matches!(err, TaxonomyLoaderError::HttpError(_, ref message) if message.contains("byte limit")),
            "expected byte-limit HttpError, got {err:?}"
        );
    }
}
