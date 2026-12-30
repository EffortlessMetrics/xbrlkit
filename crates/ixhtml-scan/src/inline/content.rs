//! Render one XML fact according to its own escape setting, including the
//! contents of its continuation chain. Do not follow nested facts' chains.
use crate::continuation::{Links, Location};
use crate::markup::{self, Attribute, Base, XHTML};
use roxmltree::{Document, Node};
use xbrlkit_report_types::ValidationFinding;

use super::{finding, is_exclude, is_inline_element, is_inline_namespace};

pub(super) struct Content<'a, 'input> {
    base: Base,
    links: Links<'a, Node<'a, 'input>>,
}

fn location(node: Node<'_, '_>) -> Location {
    Location {
        member: 0,
        range: node.range(),
    }
}

impl<'a, 'input> Content<'a, 'input> {
    pub fn new(document: &'a Document<'input>, member: &str) -> Self {
        let mut base = Base::new(member);
        let mut links = Links::new();
        for node in document.descendants().filter(Node::is_element) {
            let next = node.attribute("continuedAt");
            if is_inline_namespace(node.tag_name().namespace()) {
                links.reference(next);
            }
            if let Some(id) = node.attribute("id") {
                if is_inline_element(&node, "continuation") {
                    links.insert(id, location(node), next, node);
                } else {
                    links.other_id(id);
                }
            }
            if html(node)
                && node.tag_name().name() == "base"
                && node.parent_element().is_some_and(|p| {
                    html(p)
                        && p.tag_name().name() == "head"
                        && p.parent_element() == Some(document.root_element())
                })
                && let Some(href) = node.attribute("href")
            {
                base.declare(href);
            }
        }
        Self { base, links }
    }

    pub fn render(
        &self,
        node: Node<'a, 'input>,
        member: &str,
        concept: &str,
    ) -> Result<(String, bool), ValidationFinding> {
        let error = |message: &str| {
            finding(
                "XBRL.INLINE.ESCAPE",
                "error",
                member,
                format!("Cannot extract escaped content for '{concept}': {message}"),
            )
            .with_subject(concept.to_owned())
        };
        let escaped = is_inline_element(&node, "nonNumeric")
            && markup::escaped(node.attribute("escape")).map_err(error)?;
        let mut value = String::new();
        append(node, &mut value, escaped, &self.base).map_err(error)?;
        if let Some(next) = node.attribute("continuedAt") {
            let parts = self
                .links
                .follow(&location(node), Some(next))
                .map_err(|message| super::finding_for_continuation(member, concept, &message))?;
            for part in parts {
                append(part, &mut value, escaped, &self.base).map_err(error)?;
            }
        }
        Ok((value, escaped))
    }
}

fn html(node: Node<'_, '_>) -> bool {
    match node.tag_name().namespace() {
        // roxmltree preserves an explicit default namespace reset as "".
        // As in the fragment scanner, only unprefixed names fall back to HTML.
        Some("") => !name(node).contains(':'),
        ns => matches!(ns, None | Some(XHTML)),
    }
}

fn name<'a>(node: Node<'a, '_>) -> &'a str {
    // lookup_prefix cannot distinguish aliases in the same namespace.
    node.document().input_text()[node.range()]
        .trim_start_matches('<')
        .split([' ', '\t', '\r', '\n', '/', '>'])
        .next()
        .unwrap_or_default()
}

fn append(
    root: Node<'_, '_>,
    out: &mut String,
    escaped: bool,
    base: &Base,
) -> Result<(), &'static str> {
    // Iterative traversal keeps deeply nested filing markup off the call stack.
    let mut stack: Vec<_> = root.children().rev().map(|child| (child, false)).collect();
    while let Some((node, closing)) = stack.pop() {
        if closing {
            markup::end(out, name(node));
        } else if node.is_text() {
            let text = node.text().unwrap_or_default();
            if escaped {
                markup::text(out, text);
            } else {
                out.push_str(text);
            }
        } else if node.is_element() && !is_exclude(&node) {
            if escaped && !is_inline_namespace(node.tag_name().namespace()) {
                let source = node.document().input_text();
                let attrs = node
                    .attributes()
                    .map(|a| Attribute {
                        name: &source[a.range_qname()],
                        namespace: a.namespace(),
                        value: a.value(),
                    })
                    .collect();
                // This traversal serializes just one fact at a time.
                markup::start(out, name(node), html(node), attrs, base, 1)?;
                if html(node) && markup::void_element(node.tag_name().name()) {
                    if node.has_children() {
                        return Err("void HTML element has child content");
                    }
                } else {
                    stack.push((node, true));
                }
            }
            stack.extend(node.children().rev().map(|child| (child, false)));
        }
    }
    Ok(())
}
