//! Shared XML parsing and path-resolution utilities for taxonomy loaders.

use crate::error::TaxonomyLoaderError;
use roxmltree::{Document, Node};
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

/// XML Schema attributes on elements and arcs are unqualified.
pub(crate) fn unqualified_attribute<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|attr| attr.namespace().is_none() && attr.name() == name)
        .map(|attr| attr.value())
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Reference {
    pub document: String,
    pub fragment: Option<String>,
}

/// Discovery and element lookup must resolve the exact same URI. Apply
/// inherited XML Base values outermost first. Decode a fragment only after
/// separating it from the document so encoded delimiters stay in the ID.
pub(crate) fn resolve_reference(path: &str, node: Node<'_, '_>, href: &str) -> Reference {
    const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
    let bases: Vec<_> = node
        .ancestors()
        .filter_map(|n| n.attribute((XML_NS, "base")))
        .map(str::trim)
        .map(|base| base.split_once('#').map_or(base, |(path, _)| path))
        .filter(|base| !base.is_empty())
        .collect();
    let mut document = path.to_string();
    for base in bases.into_iter().rev() {
        document = resolve_against(&document, base);
        if !has_uri_scheme(&document)
            && (base.ends_with(['/', '\\'])
                || matches!(base.rsplit(['/', '\\']).next(), Some("." | "..")))
            && !document.ends_with(['/', '\\'])
        {
            document.push('/');
        }
    }
    let href = href.trim();
    let (location, fragment) = href.split_once('#').map_or((href, None), |(location, id)| {
        let id = percent_encoding::percent_decode_str(id)
            .decode_utf8()
            .map_or_else(|_| id.to_string(), std::borrow::Cow::into_owned);
        (location, Some(id))
    });
    if !location.is_empty() {
        document = resolve_against(&document, location);
    }
    Reference { document, fragment }
}

fn resolve_against(base: &str, location: &str) -> String {
    if has_uri_scheme(base) || base.ends_with(['/', '\\']) {
        resolve_path(base, location)
    } else {
        resolve_path(&base_dir_from_path(base), location)
    }
}

/// Return a drive root even when interpreting a Windows path on Unix.
fn drive_root(path: &str) -> Option<&str> {
    let root = path.get(..3)?;
    (root.starts_with(|c: char| c.is_ascii_alphabetic())
        && (root.ends_with(":\\") || root.ends_with(":/")))
    .then_some(root)
}

/// Resolves a schema or linkbase reference against the base directory returned
/// by [`base_dir_from_path`].
///
/// References are URIs, so equal documents must resolve to equal strings: the
/// result keys the circular-import guard, the cache and the element index.
/// `.` and `..` are collapsed, fragments are dropped, and references resolved
/// against a local directory are percent-decoded.
///
/// A reference that leaves a local base for a network or device path is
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
    let joined = if base_dir.is_empty() || drive_root(&decoded).is_some() {
        decoded.to_string()
    } else if let Some(relative) = decoded.strip_prefix(['/', '\\']) {
        // An absolute URI path replaces the local directory. A Windows
        // reference without a drive letter stays on the base drive.
        match drive_root(base_dir) {
            Some(root) => format!("{root}{relative}"),
            None => decoded.to_string(),
        }
    } else if base_dir.ends_with(['/', '\\']) {
        format!("{base_dir}{decoded}")
    } else {
        format!("{base_dir}/{decoded}")
    };
    let resolved = normalize_location(&joined);
    // Normalization can expose a prefix, as in `\.\??\UNC\host\share`.
    if is_network_path(&decoded) || (is_network_path(&resolved) && !is_network_path(base_dir)) {
        // Without `?`, which would hide the path as a query in the error.
        let location = decoded.trim_start_matches(['/', '\\', '?', '.']);
        return format!("file://{}", location.replace('\\', "/"));
    }
    // Unix follows symlinks before processing the following parent
    // component. Don't collapse it away before asking the filesystem.
    // Entrypoints already have an absolute base. A relative base must
    // remain relative and independent of the caller's current directory.
    if cfg!(unix)
        && joined.starts_with('/')
        && !is_network_path(&joined)
        && joined.split('/').any(|part| part == "..")
    {
        let path = std::path::Path::new(&joined);
        if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
            && let Ok(canonical) = parent.canonicalize()
        {
            return canonical.join(name).to_string_lossy().into_owned();
        }
    }
    resolved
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
    // Elsewhere `//x` and `/??/x` are ordinary local paths.
    let is_network = is_network_path(location) && (cfg!(windows) || location.starts_with('\\'));
    let (mut root, rest) = if is_network && let Some(rest) = location.strip_prefix(separator) {
        (separator.to_string(), rest)
    } else if let Some((drive, rest)) = location.split_at_checked(2)
        && drive.ends_with(':')
    {
        (drive.to_string(), rest)
    } else {
        (String::new(), location)
    };
    if rest.starts_with(['/', '\\']) {
        root.push(separator);
    }
    let rooted = root.ends_with(separator);

    let mut components: Vec<&str> = Vec::new();
    for component in rest.split(['/', '\\']) {
        // `\\host\share`, `\\?\C:` and `\\?\UNC\host\share` are roots `..`
        // cannot leave.
        let root_components = match components.as_slice() {
            _ if !is_network => 0,
            ["?" | "." | "??", unc, ..] if unc.eq_ignore_ascii_case("UNC") => 4,
            _ => 2,
        };
        match component {
            // `\\.\` is the device namespace, not the current directory.
            "." if is_network && components.is_empty() => components.push(component),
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

/// Returns true for a path that Windows opens through a network or device
/// namespace: `\\host\…`, `\\?\…`, `\\.\…` or `\??\…`.
fn is_network_path(path: &str) -> bool {
    path.strip_prefix(['/', '\\']).is_some_and(|rest| {
        rest.strip_prefix("??")
            .unwrap_or(rest)
            .starts_with(['/', '\\'])
    })
}

/// Returns the location of a caller-supplied entrypoint in the spelling that
/// references to it resolve to.
pub(crate) fn entrypoint_location(entrypoint: &str) -> String {
    let path = std::path::Path::new(entrypoint);
    match (path.parent(), path.file_name()) {
        (Some(directory), Some(name))
            if !cfg!(windows) && !has_uri_scheme(entrypoint.trim_start()) =>
        {
            std::path::Path::new(&directory_location(directory))
                .join(name)
                .to_string_lossy()
                .into_owned()
        }
        _ => normalize_location(entrypoint),
    }
}

/// Returns the location of a caller-supplied local directory in the spelling
/// that references resolve against.
///
/// Outside Windows, `link/..` is the parent of the directory that `link` points
/// to, so only the file system can collapse it. A directory that cannot be
/// resolved keeps its spelling, so that opening it reports the reason.
pub(crate) fn directory_location(directory: &std::path::Path) -> String {
    let written = directory.to_string_lossy();
    if cfg!(windows) {
        return normalize_location(&written);
    }
    let directory = if written.is_empty() { "." } else { &*written };
    std::fs::canonicalize(directory)
        .ok()
        .and_then(|path| path.into_os_string().into_string().ok())
        .unwrap_or_else(|| directory.to_string())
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
    fn resolve_path_returns_one_spelling_per_document() -> anyhow::Result<()> {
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
            ("/filing", "/filing/types.xsd", "/filing/types.xsd"),
            ("/filing/", "/other/types.xsd", "/other/types.xsd"),
            (
                r"C:\filing\sub",
                "/filing/types.xsd",
                r"C:\filing\types.xsd",
            ),
            (r"C:\filing", r"D:\other\types.xsd", r"D:\other\types.xsd"),
            ("C:/filing/", "/types.xsd", "C:/types.xsd"),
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
            (
                r"\\.\UNC\srv\share",
                r"..\x.xsd",
                r"\\.\UNC\srv\share\x.xsd",
            ),
            (r"\??\C:\t", r"..\..\x.xsd", r"\??\C:\x.xsd"),
            // A root base never combines with a reference into a UNC path.
            ("/", "x.xsd", "/x.xsd"),
            ("/", "/x.xsd", "/x.xsd"),
            ("/", "srv/share/x.xsd", "/srv/share/x.xsd"),
            ("/", "/srv/share/x.xsd", "/srv/share/x.xsd"),
            (r"\", "x.xsd", r"\x.xsd"),
            (r"\", "srv/share/x.xsd", r"\srv\share\x.xsd"),
            (r"\", r"\srv\share\x.xsd", r"\srv\share\x.xsd"),
            (r"C:\", "/x.xsd", r"C:\x.xsd"),
            // References are URIs, also when percent-encoded.
            ("/t", " my%20ext.xsd#id ", "/t/my ext.xsd"),
            ("/t/a", "%2e%2e/x.xsd", "/t/x.xsd"),
            ("/t", "100%.xsd", "/t/100%.xsd"),
            // Another host is never a local path.
            ("", "//srv/share/x.xsd", "file://srv/share/x.xsd"),
            ("", r"\\srv\share\x.xsd", "file://srv/share/x.xsd"),
            ("", "/%2Fsrv/share/x.xsd", "file://srv/share/x.xsd"),
            ("t", "//srv/share/x.xsd", "file://srv/share/x.xsd"),
            ("", r"\??\UNC\srv\share\x.xsd", "file://UNC/srv/share/x.xsd"),
            (
                "",
                r"\.\??\UNC\srv\share\x.xsd",
                "file://UNC/srv/share/x.xsd",
            ),
            (r"\", "??/UNC/srv/x.xsd", "file://UNC/srv/x.xsd"),
            (r"\t", "../??/UNC/srv/x.xsd", "file://UNC/srv/x.xsd"),
        ] {
            anyhow::ensure!(
                resolve_path(base, reference) == expected,
                "{reference:?} against {base:?}"
            );
        }

        Ok(())
    }

    #[test]
    fn xml_base_resolves_rooted_and_fragment_only_locations() -> anyhow::Result<()> {
        for (document, base, expected) in [
            ("/filing/main.xsd", "#keep", "/filing/types.xsd"),
            ("/filing/main.xsd", "/filing/", "/filing/types.xsd"),
            ("/filing/main.xsd", "dir/#keep", "/filing/dir/types.xsd"),
            (
                "https://a.test/filing/main.xsd",
                "#keep",
                "https://a.test/filing/types.xsd",
            ),
        ] {
            let xml = format!(r#"<include xml:base="{base}"/>"#);
            let doc = Document::parse(&xml)?;
            let reference = resolve_reference(document, doc.root_element(), "types.xsd");
            anyhow::ensure!(
                reference.document == expected,
                "{document} {base} -> {reference:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn base_dir_from_url_is_the_document_directory() -> anyhow::Result<()> {
        for (document, expected) in [
            ("https://h.com/a/x.xsd", "https://h.com/a/"),
            ("https://h.com/x.xsd?v=/a/b", "https://h.com/"),
            ("https://h.com/", "https://h.com/"),
        ] {
            anyhow::ensure!(base_dir_from_path(document) == expected);
        }

        Ok(())
    }
}
