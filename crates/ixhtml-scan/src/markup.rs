//! Serialized relevant content for escaped non-numeric facts (Inline XBRL
//! 1.1 §11.1). Values remain untrusted filing data. No fetching or rendering.
use iri_string::types::{IriAbsoluteStr, IriReferenceStr};
use std::cell::Cell;

// Bound amplification from repeating long bases, separately from ordinary
// text and absolute links. The budget is shared by all facts in a member.
const MAX_BASE_BYTES: usize = 16 * 1024 * 1024;

pub(super) const XHTML: &str = "http://www.w3.org/1999/xhtml";

pub(super) fn escaped(value: Option<&str>) -> Result<bool, &'static str> {
    match value.map(str::trim) {
        Some("true" | "1") => Ok(true),
        None | Some("false" | "0") => Ok(false),
        _ => Err("invalid escape attribute"),
    }
}

/// Only an explicitly supplied URI can serve as a document address. Never
/// derive an absolute URI from a local working directory or an archive path.
#[derive(Default)]
pub(super) struct Base {
    document: Option<String>,
    declared: Option<String>,
    ambiguous: bool,
    charged_bytes: Cell<usize>,
}

// Trim only XML whitespace. Keep internal spaces as part of the path.
fn encoded_uri(value: &str) -> String {
    value
        .trim_matches([' ', '\t', '\n', '\r'])
        .replace(' ', "%20")
}

impl Base {
    pub fn new(member: &str) -> Self {
        Self {
            document: member.split_once("://").and_then(|(scheme, _)| {
                (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
                    .then(|| member.to_owned())
            }),
            ..Self::default()
        }
    }

    pub fn declare(&mut self, href: &str) {
        self.ambiguous |= self.declared.replace(encoded_uri(href)).is_some();
    }

    fn uri(
        &self,
        value: &str,
        codebase: Option<&str>,
        copies: usize,
    ) -> Result<String, &'static str> {
        let encoded = encoded_uri(value);
        let reference = IriReferenceStr::new(&encoded).map_err(|_| "invalid URI reference")?;
        if reference.to_iri().is_ok() {
            return Ok(encoded);
        }
        if self.ambiguous {
            return Err("multiple HTML base elements");
        }
        let base = codebase
            .or(self.declared.as_deref())
            .or(self.document.as_deref())
            .ok_or("relative URI without a document URI or HTML base")?;
        // Pay for all retained copies before resolving or appending. Do a
        // cheap size check first so an exhausted budget cannot force a
        // rescan of a long base on every relative link. A literal ampersand
        // in a valid IRI occupies five bytes in an escaped attribute.
        let remaining = MAX_BASE_BYTES - self.charged_bytes.get();
        let raw = base.len().saturating_mul(copies);
        if raw > remaining {
            return Err("relative URI base expansion exceeds 16 MiB");
        }
        let extra = base
            .matches('&')
            .count()
            .saturating_mul(4)
            .saturating_mul(copies);
        if extra > remaining - raw {
            return Err("relative URI base expansion exceeds 16 MiB");
        }
        self.charged_bytes
            .set(self.charged_bytes.get() + raw + extra);
        let base = IriAbsoluteStr::new(base).map_err(|_| "invalid absolute HTML base")?;
        let resolved = reference.resolve_against(base);
        resolved
            .ensure_rfc3986_normalizable()
            .map_err(|_| "unsupported URI resolution")?;
        Ok(resolved.to_string())
    }
}

pub(super) fn void_element(local: &str) -> bool {
    matches!(
        local,
        "area"
            | "base"
            | "basefont"
            | "br"
            | "col"
            | "frame"
            | "hr"
            | "img"
            | "input"
            | "isindex"
            | "link"
            | "meta"
            | "param"
    )
}

fn uri_attribute(tag: &str, name: &str) -> bool {
    matches!(
        (tag, name),
        ("a" | "area" | "link" | "base", "href")
            | ("blockquote" | "del" | "ins" | "q", "cite")
            | ("form", "action")
            | ("img" | "input", "src" | "usemap")
            | ("img" | "frame" | "iframe", "longdesc")
            | ("frame" | "iframe" | "script", "src")
            | (
                "object",
                "codebase" | "classid" | "data" | "archive" | "usemap"
            )
            | ("body", "background")
            | ("head", "profile")
    )
}

pub(super) fn text(out: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

pub(super) struct Attribute<'a> {
    pub name: &'a str,
    pub namespace: Option<&'a str>,
    pub value: &'a str,
}

fn attribute(out: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            _ => out.push(ch),
        }
    }
}

/// Attribute order follows expanded names, while spelling comes from the
/// source `QName`. Namespace declarations are not ordinary attributes.
pub(super) fn start(
    out: &mut String,
    name: &str,
    html: bool,
    mut attrs: Vec<Attribute<'_>>,
    base: &Base,
    copies: usize,
) -> Result<(), &'static str> {
    let tag = if html {
        name.rsplit(':').next().unwrap_or(name)
    } else {
        ""
    };
    out.push('<');
    out.push_str(name);
    attrs.sort_by(|a, b| {
        a.namespace
            .cmp(&b.namespace)
            .then_with(|| a.name.rsplit(':').next().cmp(&b.name.rsplit(':').next()))
    });
    let codebase = if tag == "object" {
        attrs
            .iter()
            .find(|a| a.name == "codebase" && !a.value.is_empty())
            .map(|a| {
                base.uri(a.value, None, 1).map(|mut s| {
                    if !s.ends_with('/') {
                        s.push('/');
                    }
                    s
                })
            })
            .transpose()?
    } else {
        None
    };
    for attr in attrs {
        out.push(' ');
        out.push_str(attr.name);
        out.push_str("=\"");
        if uri_attribute(tag, attr.name) {
            match (tag, attr.name) {
                ("object", "archive") => {
                    for (i, entry) in attr.value.split_ascii_whitespace().enumerate() {
                        if i > 0 {
                            out.push(' ');
                        }
                        attribute(out, &base.uri(entry, codebase.as_deref(), copies)?);
                    }
                }
                ("object", "classid" | "data") => {
                    attribute(out, &base.uri(attr.value, codebase.as_deref(), copies)?);
                }
                _ => attribute(out, &base.uri(attr.value, None, copies)?),
            }
        } else {
            attribute(out, attr.value);
        }
        out.push('"');
    }
    if void_element(tag) {
        out.push('/');
    }
    out.push('>');
    Ok(())
}

pub(super) fn end(out: &mut String, name: &str) {
    out.push_str("</");
    out.push_str(name);
    out.push('>');
}

#[cfg(test)]
mod tests {
    use super::{Base, MAX_BASE_BYTES};

    #[test]
    fn bound_amplification_without_filtering_absolute_links() {
        let address = "https://example.org/a/";
        let base = Base::new(address);
        base.charged_bytes.set(MAX_BASE_BYTES - address.len());
        assert_eq!(base.uri("x", None, 1).unwrap(), "https://example.org/a/x");
        assert!(base.uri("y", None, 1).is_err());
        assert_eq!(
            base.uri("https://example.org/z", None, usize::MAX).unwrap(),
            "https://example.org/z"
        );
    }

    #[test]
    fn escaped_base_bytes_count_per_copy_without_overflow() {
        let address = "https://example.org/a&b/";
        let base = Base::new(address);
        assert!(base.uri("x", None, usize::MAX).is_err());
        assert_eq!(base.charged_bytes.get(), 0);
        base.charged_bytes
            .set(MAX_BASE_BYTES - 2 * (address.len() + 4));
        assert_eq!(base.uri("x", None, 2).unwrap(), "https://example.org/a&b/x");
        assert_eq!(base.charged_bytes.get(), MAX_BASE_BYTES);
    }

    #[test]
    fn loose_html_with_a_cleared_default_namespace() {
        for input in [
            r#"<ix:nonNumeric escape="1">a<br/>b</ix:nonNumeric>"#,
            r#"<ix:nonNumeric escape="1">a<br xmlns="">b</ix:nonNumeric>"#,
            r#"<ix:nonNumeric escape="1" xmlns="">a<br></br>b</ix:nonNumeric>"#,
            r#"<ix:nonNumeric escape="1" xmlns="urn:foreign">a<br xmlns=""></br>b</ix:nonNumeric>"#,
            r#"<ix:nonNumeric escape="1" xmlns="urn:foreign">a<br xmlns=""/>b</ix:nonNumeric>"#,
        ] {
            let report = crate::assemble(&[("a.html", input)]);
            assert!(report.findings.is_empty(), "{input} {:?}", report.findings);
            assert_eq!(report.facts[0].value, "a<br/>b");
        }
        let input = r#"<ix:nonNumeric escape="1">a<br xmlns="urn:foreign">b</ix:nonNumeric>"#;
        let report = crate::assemble(&[("a.html", input)]);
        assert_eq!(report.findings[0].rule_id, "XBRL.INLINE.ESCAPE");
        assert_eq!(report.facts[0].value, "");
    }

    #[test]
    fn nested_captures_share_a_member_budget_for_relative_links() {
        let address = "https://example.org/a/";
        let link = r#"<a href="https://example.org/a/x">x</a>"#;
        // Leave room for one or two copies without allocating megabytes.
        let nested = |copies: usize, exclude: bool| {
            let mut scanner = crate::Scanner {
                base: Base::new(address),
                ..crate::Scanner::default()
            };
            scanner
                .base
                .charged_bytes
                .set(MAX_BASE_BYTES - copies * address.len());
            let mut ids = Vec::new();
            scanner.start(r#"ix:nonNumeric escape="1""#, &mut ids);
            if exclude {
                scanner.start("ix:exclude", &mut ids);
            }
            scanner.start(r#"ix:nonNumeric escape="1""#, &mut ids);
            scanner.start(r#"a href="x""#, &mut ids);
            scanner.characters("x", false);
            scanner.end("a");
            scanner.end("ix:nonNumeric");
            if exclude {
                scanner.end("ix:exclude");
            }
            scanner.end("ix:nonNumeric");
            scanner
                .fragments
                .into_iter()
                .map(|f| f.markup)
                .collect::<Vec<_>>()
        };
        let over = nested(1, false);
        assert_eq!(over.len(), 2);
        assert!(
            over.iter()
                .all(|v| *v == Err("relative URI base expansion exceeds 16 MiB"))
        );
        assert_eq!(
            nested(2, false),
            [Ok(link.to_string()), Ok(link.to_string())]
        );
        let excluded = nested(1, true);
        assert_eq!(excluded[0], Ok(String::new()));
        assert_eq!(excluded[2], Ok(link.to_string()));
    }
}
