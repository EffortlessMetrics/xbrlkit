//! Shared XML parsing and path-resolution utilities for taxonomy loaders.

use crate::error::TaxonomyLoaderError;
use roxmltree::Document;
use std::collections::HashMap;

/// Extracts namespace prefix-to-URI mappings from the root element of a document.
pub(crate) fn extract_namespaces(doc: &Document<'_>) -> HashMap<String, String> {
    let mut ns_map = HashMap::new();
    for ns in doc.root_element().namespaces() {
        let prefix = ns.name().unwrap_or("");
        ns_map.insert(prefix.to_string(), ns.uri().to_string());
    }
    ns_map
}

/// Checks that a remote document is complete XML with a schema or linkbase root.
pub(crate) fn check_document_root(content: &str) -> Result<(), TaxonomyLoaderError> {
    let doc = Document::parse(content)?;
    let root = doc.root_element();
    if root.has_tag_name(("http://www.w3.org/2001/XMLSchema", "schema"))
        || root.has_tag_name(("http://www.xbrl.org/2003/linkbase", "linkbase"))
    {
        Ok(())
    } else {
        Err(TaxonomyLoaderError::MissingElement(format!(
            "schema or linkbase root (found {:?})",
            root.tag_name().name()
        )))
    }
}

/// Resolves a schema or linkbase reference against the base directory returned
/// by [`base_dir_from_path`].
///
/// References are URIs, so equal documents must resolve to equal strings: the
/// result keys the circular-import guard, the cache and the element index.
/// `.` and `..` are collapsed, fragments are dropped, and references resolved
/// against a local directory are percent-decoded.
///
/// A reference that names another host (`//host/…`, UNC and device paths) is
/// returned as a `file://host/…` URL, which the loader refuses, because
/// opening it as a path would make Windows contact that host.
pub(crate) fn resolve_path(base_dir: &str, reference: &str) -> String {
    let reference = reference.trim();
    if has_uri_scheme(reference) {
        return normalize_location(reference);
    }
    if has_uri_scheme(base_dir) {
        return url::Url::parse(base_dir)
            .and_then(|base| base.join(reference))
            .ok()
            // `C:\x` joins to a URL with scheme `c`, which must never be read
            // back as a local drive path.
            .filter(|url| matches!(url.scheme(), "http" | "https"))
            .map_or_else(|| format!("{base_dir}{reference}"), without_fragment);
    }

    let path = reference
        .split_once('#')
        .map_or(reference, |(path, _)| path);
    let decoded = percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .unwrap_or_else(|_| path.into());
    if let Some(network_path) = strip_network_prefix(&decoded) {
        return format!("file://{}", network_path.replace('\\', "/"));
    }
    if base_dir.is_empty() {
        normalize_location(&decoded)
    } else {
        normalize_location(&format!("{base_dir}/{decoded}"))
    }
}

/// Returns the canonical spelling of an absolute URL or a local path.
///
/// URLs follow the WHATWG serialization without a fragment. Local paths have
/// `.`, `..` and repeated separators collapsed lexically, and use the first
/// separator they contain throughout. Both `/` and `\` separate components,
/// because taxonomies written on Windows are read on other hosts.
pub(crate) fn normalize_location(location: &str) -> String {
    // URL parsers ignore surrounding whitespace, which a file name may contain.
    if location.trim() != location && has_uri_scheme(location.trim()) {
        return normalize_location(location.trim());
    }
    if has_uri_scheme(location) {
        // An unparsable URL stays as written and is reported when fetched.
        return url::Url::parse(location).map_or_else(|_| location.to_string(), without_fragment);
    }

    let separator = location
        .chars()
        .find(|c| matches!(c, '/' | '\\'))
        .unwrap_or('/');
    let is_unc = if cfg!(windows) {
        strip_network_prefix(location).is_some()
    } else {
        location.starts_with(r"\\")
    };
    let (mut root, rest) = if is_unc {
        (format!("{separator}{separator}"), &location[2..])
    } else if location.as_bytes().get(1) == Some(&b':') {
        (location[..2].to_string(), &location[2..])
    } else {
        (String::new(), location)
    };
    if !is_unc && rest.starts_with(['/', '\\']) {
        root.push(separator);
    }
    let rooted = root.ends_with(separator);

    let mut components: Vec<&str> = Vec::new();
    for component in rest.split(['/', '\\']) {
        // `\\host\share` and `\\?\UNC\host\share` are roots `..` cannot leave.
        let root_components = match components.as_slice() {
            _ if !is_unc => 0,
            ["?", unc, ..] if unc.eq_ignore_ascii_case("UNC") => 4,
            _ => 2,
        };
        match component {
            "" | "." => {}
            ".." if components.len() > root_components && components.last() != Some(&"..") => {
                components.pop();
            }
            ".." if rooted => {}
            _ => components.push(component),
        }
    }
    root + &components.join(separator.encode_utf8(&mut [0; 4]))
}

/// Returns true for a leading RFC 3986 scheme of two or more characters; a
/// single letter is a Windows drive.
pub(crate) fn has_uri_scheme(location: &str) -> bool {
    location.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    })
}

fn strip_network_prefix(path: &str) -> Option<&str> {
    path.strip_prefix(['/', '\\'])?.strip_prefix(['/', '\\'])
}

fn without_fragment(mut url: url::Url) -> String {
    url.set_fragment(None);
    url.into()
}

/// Extracts the parent directory of `base_path` as a lossy String.
///
/// Returns an empty string if there is no parent. For a URL the result is the
/// directory URL, always ending in `/`.
pub(crate) fn base_dir_from_path(base_path: &str) -> String {
    if has_uri_scheme(base_path)
        && let Ok(directory) = url::Url::parse(base_path).and_then(|url| url.join("."))
    {
        return directory.into();
    }

    let native_parent = std::path::Path::new(base_path)
        .parent()
        .map_or_default(|p| p.to_string_lossy().to_string());
    if !native_parent.is_empty() {
        return native_parent;
    }

    // XML references can contain Windows paths even when parsed on another host.
    // Fall back to the other separator when the host path implementation finds no
    // parent, while preserving a drive-root separator such as `C:\`.
    let Some(separator) = base_path.rfind(['/', '\\']) else {
        return String::new();
    };
    if separator == 2 && base_path.as_bytes().get(1) == Some(&b':') {
        base_path[..=separator].to_string()
    } else {
        base_path[..separator].to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_path_http_url_passthrough() -> Result<(), String> {
        let actual = resolve_path("/some/dir", "http://example.com/file.xsd");
        let expected = "http://example.com/file.xsd";
        if actual != expected {
            return Err(format!(
                "http URL passthrough: expected {expected}, got {actual}"
            ));
        }
        Ok(())
    }

    #[test]
    fn test_resolve_path_https_url_passthrough() -> Result<(), String> {
        let actual = resolve_path("/some/dir", "https://example.com/file.xsd");
        let expected = "https://example.com/file.xsd";
        if actual != expected {
            return Err(format!(
                "https URL passthrough: expected {expected}, got {actual}"
            ));
        }
        Ok(())
    }

    #[test]
    fn test_resolve_path_mixed_case_http_url_is_canonicalized() -> Result<(), String> {
        let actual = resolve_path("/some/dir", "HtTp://example.com/file.xsd");
        let expected = "http://example.com/file.xsd";
        if actual != expected {
            return Err(format!(
                "mixed-case http URL: expected {expected}, got {actual}"
            ));
        }
        Ok(())
    }

    #[test]
    fn test_resolve_path_mixed_case_https_url_is_canonicalized() -> Result<(), String> {
        let actual = resolve_path("/some/dir", "hTtPs://example.com/file.xsd");
        let expected = "https://example.com/file.xsd";
        if actual != expected {
            return Err(format!(
                "mixed-case https URL: expected {expected}, got {actual}"
            ));
        }
        Ok(())
    }

    #[test]
    fn test_resolve_path_empty_base_dir() -> Result<(), String> {
        let actual = resolve_path("", "file.xsd");
        let expected = "file.xsd";
        if actual != expected {
            return Err(format!(
                "empty base directory: expected {expected}, got {actual}"
            ));
        }
        Ok(())
    }

    #[test]
    fn test_resolve_path_relative() -> Result<(), String> {
        let actual = resolve_path("/taxonomies/2024", "imports/xbrli.xsd");
        let expected = "/taxonomies/2024/imports/xbrli.xsd";
        if actual != expected {
            return Err(format!("relative path: expected {expected}, got {actual}"));
        }
        Ok(())
    }

    #[test]
    fn test_resolve_path_trailing_slash_base() -> Result<(), String> {
        let actual = resolve_path("/taxonomies/2024/", "imports/xbrli.xsd");
        let expected = "/taxonomies/2024/imports/xbrli.xsd";
        if actual != expected {
            return Err(format!(
                "trailing slash base directory: expected {expected}, got {actual}"
            ));
        }
        Ok(())
    }

    #[test]
    fn test_resolve_path_trailing_backslash_base() -> Result<(), String> {
        let actual = resolve_path(r"C:\taxonomies\2024\", r"imports\xbrli.xsd");
        let expected = r"C:\taxonomies\2024\imports\xbrli.xsd";
        if actual != expected {
            return Err(format!(
                "trailing backslash base directory: expected {expected}, got {actual}"
            ));
        }
        Ok(())
    }

    #[test]
    fn test_base_dir_from_path_with_parent() -> Result<(), String> {
        let actual = base_dir_from_path("/taxonomies/2024/main.xsd");
        let expected = "/taxonomies/2024";
        if actual != expected {
            return Err(format!(
                "parent directory: expected {expected}, got {actual}"
            ));
        }
        Ok(())
    }

    #[test]
    fn test_base_dir_from_path_with_backslash_parent() -> Result<(), String> {
        let actual = base_dir_from_path(r"C:\taxonomies\2024\main.xsd");
        let expected = r"C:\taxonomies\2024";
        if actual != expected {
            return Err(format!(
                "backslash parent directory: expected {expected}, got {actual}"
            ));
        }
        Ok(())
    }

    #[test]
    fn test_base_dir_from_path_no_parent() -> Result<(), String> {
        let actual = base_dir_from_path("main.xsd");
        if !actual.is_empty() {
            return Err(format!("path without parent: expected empty, got {actual}"));
        }
        Ok(())
    }

    #[test]
    fn test_extract_namespaces_basic() -> Result<(), String> {
        let xml =
            r#"<root xmlns:xsd="http://www.w3.org/2001/XMLSchema" xmlns="http://default.ns"/>"#;
        let doc =
            Document::parse(xml).map_err(|error| format!("parse namespace fixture: {error}"))?;
        let ns = extract_namespaces(&doc);
        let xsd_uri = ns.get("xsd").map(String::as_str);
        if xsd_uri != Some("http://www.w3.org/2001/XMLSchema") {
            return Err(format!("xsd namespace: got {xsd_uri:?}"));
        }
        let default_uri = ns.get("").map(String::as_str);
        if default_uri != Some("http://default.ns") {
            return Err(format!("default namespace: got {default_uri:?}"));
        }
        Ok(())
    }

    #[test]
    fn resolve_path_returns_one_spelling_per_document() {
        for (base, reference, expected) in [
            // Remote base: RFC 3986 resolution against the document directory.
            (
                "https://h.com/a/b/",
                "../c/x.xsd",
                "https://h.com/a/c/x.xsd",
            ),
            ("https://h.com/a/b/", "/x.xsd#id", "https://h.com/x.xsd"),
            ("https://h.com/a/b/", "//o.com/x.xsd", "https://o.com/x.xsd"),
            ("https://h.com/a/", r"C:\x.xsd", r"https://h.com/a/C:\x.xsd"),
            ("https://h.com/a/", "file:///etc/x.xsd", "file:///etc/x.xsd"),
            // Local base.
            ("/t/a", "../b/./x.xsd", "/t/b/x.xsd"),
            ("/t", "../../x.xsd", "/x.xsd"),
            ("t", "../../x.xsd", "../x.xsd"),
            ("", "../x.xsd", "../x.xsd"),
            (r"C:\t\a", "../b/x.xsd", r"C:\t\b\x.xsd"),
            (r"C:\t", r"..\..\x.xsd", r"C:\x.xsd"),
            (r"\\srv\share\t", r"..\..\x.xsd", r"\\srv\share\x.xsd"),
            (
                r"\\?\UNC\srv\share",
                r"..\x.xsd",
                r"\\?\UNC\srv\share\x.xsd",
            ),
            (r"\\?\C:\t\a", "../x.xsd", r"\\?\C:\t\x.xsd"),
            // References are URIs, also when percent-encoded.
            ("/t", " my%20ext.xsd#id ", "/t/my ext.xsd"),
            ("/t/a", "%2e%2e/x.xsd", "/t/x.xsd"),
            ("/t", "100%.xsd", "/t/100%.xsd"),
            // Another host is never a local path.
            ("", "//srv/share/x.xsd", "file://srv/share/x.xsd"),
            ("", r"\\srv\share\x.xsd", "file://srv/share/x.xsd"),
            ("", "/%2Fsrv/share/x.xsd", "file://srv/share/x.xsd"),
            ("t", "//srv/share/x.xsd", "file://srv/share/x.xsd"),
        ] {
            assert_eq!(
                resolve_path(base, reference),
                expected,
                "{reference:?} against {base:?}"
            );
        }
    }

    #[test]
    fn base_dir_from_url_is_the_document_directory() {
        for (document, expected) in [
            ("https://h.com/a/x.xsd", "https://h.com/a/"),
            ("https://h.com/x.xsd?v=/a/b", "https://h.com/"),
            ("https://h.com/", "https://h.com/"),
        ] {
            assert_eq!(base_dir_from_path(document), expected);
        }
    }
}
