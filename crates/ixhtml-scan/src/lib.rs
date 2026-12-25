//! Inline HTML scanning primitives.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InlineFragment {
    pub element_name: String,
    pub fact_name: Option<String>,
    pub context_ref: Option<String>,
    pub unit_ref: Option<String>,
    pub decimals: Option<String>,
    pub value: String,
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
}

/// Scans fragments of markup that need not be well-formed XML.
///
/// Returns all inline elements in document order, including nested and hidden
/// ones. An unbound `ix` prefix is accepted in loose fixtures. Explicit
/// namespace bindings take precedence and are scoped to their element.
/// Inline names are returned as `ix:local`. Values omit excluded text and
/// resolve character references. Prefer [`parse_inline_document`] for filings.
#[must_use]
pub fn scan_inline_fragments(html: &str) -> Vec<InlineFragment> {
    scan_fragments(html)
        .into_iter()
        .map(|item| item.fragment)
        .collect()
}

struct Scanned {
    fragment: InlineFragment,
    nil: bool,
}

/// Keep only the bindings shadowed by each open tag, to avoid copying all
/// the root's taxonomy declarations at every level of the document.
struct Open<'a> {
    name: &'a str,
    previous: Vec<(String, Option<String>)>,
    value: Option<(usize, usize)>,
}

#[derive(Default)]
struct Scanner<'a> {
    open: Vec<Open<'a>>,
    namespaces: BTreeMap<String, String>,
    fragments: Vec<Scanned>,
    text: String,
}

impl<'a> Scanner<'a> {
    fn start(&mut self, tag: &'a str) {
        let (tag, empty) = tag.strip_suffix('/').map_or((tag, false), |s| (s, true));
        let (name, attributes) = parse_start_tag(tag.trim());
        let mut previous = Vec::new();
        for (key, value) in &attributes {
            let prefix = if key == "xmlns" {
                ""
            } else if let Some(prefix) = key.strip_prefix("xmlns:") {
                prefix
            } else {
                continue;
            };
            let old = self.namespaces.insert(prefix.to_string(), value.clone());
            previous.push((prefix.to_string(), old));
        }
        let (prefix, local) = name.split_once(':').unwrap_or(("", name));
        let bound = self.namespaces.get(prefix).map(String::as_str);
        let value = if inline::is_inline_namespace(bound) || (prefix == "ix" && bound.is_none()) {
            let position = (self.fragments.len(), self.text.len());
            let nil = attributes.iter().any(|(key, value)| {
                key.split_once(':').is_some_and(|(prefix, local)| {
                    !prefix.is_empty()
                        && local == "nil"
                        && self.namespaces.get(prefix).map(String::as_str) == Some(inline::XSI)
                        && matches!(value.trim(), "true" | "1")
                })
            });
            self.fragments.push(Scanned {
                nil,
                fragment: InlineFragment {
                    element_name: format!("ix:{local}"),
                    fact_name: attributes.get("name").cloned(),
                    context_ref: attributes.get("contextRef").cloned(),
                    unit_ref: attributes.get("unitRef").cloned(),
                    decimals: attributes.get("decimals").cloned(),
                    value: String::new(),
                    attributes,
                },
            });
            Some(position)
        } else {
            None
        };
        self.open.push(Open {
            name,
            previous,
            value,
        });
        if empty {
            self.end(name);
        }
    }

    fn end(&mut self, name: &str) {
        let Some(position) = self.open.iter().rposition(|element| element.name == name) else {
            return;
        };
        while self.open.len() > position {
            let Some(element) = self.open.pop() else {
                break;
            };
            for (prefix, old) in element.previous {
                if let Some(uri) = old {
                    self.namespaces.insert(prefix, uri);
                } else {
                    self.namespaces.remove(&prefix);
                }
            }
            if self.open.len() == position
                && let Some((index, start)) = element.value
                && let Some(scanned) = self.fragments.get_mut(index)
                && let Some(value) = self.text.get(start..)
            {
                scanned.fragment.value = value.trim().to_string();
                if scanned.fragment.element_name == "ix:exclude" {
                    self.text.truncate(start);
                }
            }
        }
    }
}

fn scan_fragments(mut rest: &str) -> Vec<Scanned> {
    let mut scanner = Scanner::default();
    while let Some((data, markup)) = rest.split_once('<') {
        push_character_data(data, &mut scanner.text);
        let Some(tag) = rest.get(data.len()..) else {
            break;
        };
        if let Some((content, after)) = split_non_markup(tag) {
            scanner.text.push_str(content);
            rest = after;
            continue;
        }
        let Some((body, after)) = find_tag_end(tag)
            .and_then(|end| tag.split_at_checked(end))
            .and_then(|(body, after)| Some((body.strip_prefix('<')?, after.strip_prefix('>')?)))
        else {
            scanner.text.push('<');
            rest = markup;
            continue;
        };
        rest = after;
        if let Some(name) = body.strip_prefix('/') {
            scanner.end(name.trim());
        } else if !body.starts_with('!') {
            scanner.start(body.trim_end());
        }
    }
    scanner.fragments
}

/// Appends character data to `out`, resolving numeric character references and
/// the named ones that occur in numbers and plain text. Any other `&` is kept.
fn push_character_data(mut data: &str, out: &mut String) {
    while let Some((before, after)) = data.split_once('&') {
        out.push_str(before);
        let reference = after.split_once(['&', ';']).and_then(|(name, rest)| {
            if !after.strip_prefix(name)?.starts_with(';') {
                return None;
            }
            let ch = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                "ndash" => '\u{2013}',
                "mdash" => '\u{2014}',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => number.parse(),
                    };
                    char::from_u32(code.ok()?)?
                }
            };
            Some((ch, rest))
        });
        let (ch, rest) = reference.unwrap_or(('&', after));
        out.push(ch);
        data = rest;
    }
    out.push_str(data);
}

/// Splits a leading comment, CDATA section or processing instruction off
/// `markup`, returning the character data it contributes and what follows it.
/// An unterminated one runs to the end of the input.
fn split_non_markup(markup: &str) -> Option<(&str, &str)> {
    let (is_text, body, close) = if let Some(body) = markup.strip_prefix("<!--") {
        (false, body, "-->")
    } else if let Some(body) = markup.strip_prefix("<![CDATA[") {
        (true, body, "]]>")
    } else {
        (false, markup.strip_prefix("<?")?, "?>")
    };
    let (content, after) = body.split_once(close).unwrap_or((body, ""));
    Some((if is_text { content } else { "" }, after))
}

/// Finds the `>` that ends the tag at the start of `markup`. `None` means the
/// leading `<` does not start a tag. Only a quote that opens an attribute value
/// hides delimiters, so a stray one cannot swallow the tags that follow.
fn find_tag_end(markup: &str) -> Option<usize> {
    let body = markup.strip_prefix('<')?;
    if !body.starts_with(|ch: char| ch.is_alphabetic() || matches!(ch, '_' | '/' | '!')) {
        return None;
    }
    let mut quote = None;
    let mut after_equals = false;
    for (index, ch) in body.char_indices() {
        match (quote, ch) {
            (Some(open), _) => {
                if ch == open {
                    quote = None;
                }
            }
            (None, '"' | '\'') if after_equals => quote = Some(ch),
            (None, '>') => return index.checked_add(1),
            (None, '<') => return None,
            _ => {}
        }
        after_equals = ch == '=' || (after_equals && ch.is_whitespace());
    }
    None
}

fn parse_start_tag(body: &str) -> (&str, BTreeMap<String, String>) {
    let (name, mut rest) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
    let mut attributes = BTreeMap::new();
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let key = rest
            .split(|ch: char| ch.is_whitespace() || ch == '=')
            .next()
            .unwrap_or_default();
        let Some(after) = rest.strip_prefix(key) else {
            break;
        };
        rest = after.trim_start();
        let mut value = String::new();
        if let Some(raw) = rest.strip_prefix('=') {
            let raw = raw.trim_start();
            let (token, tail) = match raw.chars().next() {
                Some(quote @ ('"' | '\'')) => {
                    let inner = raw.strip_prefix(quote).unwrap_or(raw);
                    inner.split_once(quote).unwrap_or((inner, ""))
                }
                _ => raw.split_once(char::is_whitespace).unwrap_or((raw, "")),
            };
            push_character_data(token, &mut value);
            rest = tail;
        }
        if !key.is_empty() {
            attributes.insert(key.to_string(), value);
        }
    }
    (name, attributes)
}

#[cfg(test)]
mod tests {
    use anyhow::Context as _;

    use super::scan_inline_fragments;

    #[test]
    fn parses_inline_fact_attributes_and_value() {
        let html = r#"<html><body><ix:nonNumeric name="dei:DocumentType" contextRef="c1">10-K</ix:nonNumeric></body></html>"#;
        let fragments = scan_inline_fragments(html);

        assert_eq!(fragments.len(), 1);
        assert_eq!(fragments[0].element_name, "ix:nonNumeric");
        assert_eq!(fragments[0].fact_name.as_deref(), Some("dei:DocumentType"));
        assert_eq!(fragments[0].context_ref.as_deref(), Some("c1"));
        assert_eq!(fragments[0].value, "10-K");
    }

    #[test]
    fn captures_banned_attributes_for_rule_checks() {
        let html = r#"<html><body><ix:nonFraction name="us-gaap:Assets" contextRef="c1" xml:base="https://example.com">100</ix:nonFraction></body></html>"#;
        let fragments = scan_inline_fragments(html);

        assert_eq!(fragments.len(), 1);
        assert_eq!(
            fragments[0].attributes.get("xml:base").map(String::as_str),
            Some("https://example.com")
        );
    }

    #[test]
    fn preserves_single_quoted_attributes_containing_tag_delimiters() {
        let html = "<ix:nonNumeric name='dei:DocumentType' contextRef='c1' data='x>y'>10-K</ix:nonNumeric>";
        let fragments = scan_inline_fragments(html);

        assert_eq!(fragments.len(), 1);
        assert_eq!(fragments[0].fact_name.as_deref(), Some("dei:DocumentType"));
        assert_eq!(fragments[0].context_ref.as_deref(), Some("c1"));
        assert_eq!(
            fragments[0].attributes.get("data").map(String::as_str),
            Some("x>y")
        );
        assert_eq!(fragments[0].value, "10-K");
    }

    /// Name and value of every fragment.
    fn scanned(html: &str) -> Vec<(String, String)> {
        scan_inline_fragments(html)
            .into_iter()
            .map(|fragment| (fragment.element_name, fragment.value))
            .collect()
    }

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_string(), value.to_string())
    }

    #[test]
    fn finds_elements_nested_in_facts_and_headers() -> anyhow::Result<()> {
        let html = r#"<ix:header><ix:hidden><ix:tuple/></ix:hidden><ix:references target="t"></ix:references></ix:header>
            <ix:nonNumeric name="note">Note <ix:nonNumeric name="inner">in<b>ner</b></ix:nonNumeric > and <ix:fraction>1/2</ix:fraction> end</ix:nonNumeric>"#;
        anyhow::ensure!(
            scanned(html)
                == [
                    pair("ix:header", ""),
                    pair("ix:hidden", ""),
                    pair("ix:tuple", ""),
                    pair("ix:references", ""),
                    pair("ix:nonNumeric", "Note inner and 1/2 end"),
                    pair("ix:nonNumeric", "inner"),
                    pair("ix:fraction", "1/2"),
                ]
        );
        anyhow::ensure!(
            scan_inline_fragments(html)
                .get(3)
                .context("references")?
                .attributes
                .contains_key("target")
        );

        Ok(())
    }

    #[test]
    fn values_drop_excluded_text_and_resolve_references() -> anyhow::Result<()> {
        let html = "<ix:nonFraction>1&#160;0&#x30;0<ix:exclude> (<ix:nonNumeric>a</ix:nonNumeric>)</ix:exclude></ix:nonFraction>
            <ix:nonNumeric>A&amp;lt;&mdash;&other; & B</ix:nonNumeric>";
        anyhow::ensure!(
            scanned(html)
                == [
                    pair("ix:nonFraction", "1\u{a0}000"),
                    pair("ix:exclude", "(a)"),
                    pair("ix:nonNumeric", "a"),
                    pair("ix:nonNumeric", "A&lt;\u{2014}&other; & B"),
                ]
        );

        Ok(())
    }

    #[test]
    fn comments_and_cdata_are_not_markup() -> anyhow::Result<()> {
        let html = r"<!-- > <ix:fraction/> --><?pi <ix:tuple/> ?>
            <ix:nonNumeric>a<!-- <b>x</b> --><![CDATA[<ix:tuple/>]]></ix:nonNumeric>";
        anyhow::ensure!(scanned(html) == [pair("ix:nonNumeric", "a<ix:tuple/>")]);

        Ok(())
    }

    #[test]
    fn follows_other_prefixes_bound_to_an_inline_namespace() -> anyhow::Result<()> {
        let html = r#"<html xmlns:i="http://www.xbrl.org/2013/inlineXBRL" xmlns:o="urn:other">
            <i:fraction>1</i:fraction><o:tuple>2</o:tuple>
            <p xmlns:i="urn:other"><i:tuple/></p>
            <i:tuple/><ix:tuple xmlns:ix="urn:other"/>
            <tuple xmlns="http://www.xbrl.org/2008/inlineXBRL"/></html><i:tuple/>"#;
        anyhow::ensure!(
            scanned(html)
                == [
                    pair("ix:fraction", "1"),
                    pair("ix:tuple", ""),
                    pair("ix:tuple", "")
                ]
        );

        Ok(())
    }

    #[test]
    fn malformed_markup_does_not_hide_later_elements() -> anyhow::Result<()> {
        let html = r#"<p it's>1 < 2 <a title="x>y" <ix:tuple><ix:nonNumeric>a</ix:nonNumeric>"#;
        anyhow::ensure!(scanned(html) == [pair("ix:tuple", ""), pair("ix:nonNumeric", "a")]);

        Ok(())
    }
}

mod assemble;
mod inline;
mod numeric;
mod transform;

pub use assemble::assemble;
pub use inline::{
    InlineDocument, InlineFact, InlineParseError, InlineUsage, InlineUsageKind, Unit, UnitSet,
    parse_inline_document,
};
pub use numeric::{NumericError, normalize_numeric};
pub use transform::{TransformError, transform_by_name, transform_non_numeric};
