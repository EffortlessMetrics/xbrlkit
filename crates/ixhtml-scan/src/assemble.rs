//! IXDS assembly from one or more inline members (folded from the former
//! `xbrlkit-ixds-assemble` package).

use crate::{Scanned, continuation::Links, markup, scan_fragments};
use xbrlkit_report_types::{CanonicalReport, Fact, ValidationFinding};

impl Scanned {
    fn attr(&self, name: &str) -> Option<&str> {
        self.fragment.attributes.get(name).map(String::as_str)
    }

    fn part(&self, escaped: bool) -> Result<&str, &'static str> {
        if self.location.range.is_empty() {
            return Err("unclosed inline element");
        }
        if escaped {
            self.markup.as_deref().map_err(|e| *e)
        } else {
            Ok(&self.fragment.value)
        }
    }

    fn resolve(&self, links: &Links<'_, &Self>, member: &str) -> Result<String, ValidationFinding> {
        let fragment = &self.fragment;
        let concept = fragment
            .fact_name
            .as_ref()
            .unwrap_or(&fragment.element_name);
        let problem = |reason: &str| {
            ValidationFinding::new(
                "XBRL.INLINE.ESCAPE",
                "error",
                format!("Cannot extract escaped content for '{concept}': {reason}"),
            )
            .with_member(member)
            .with_subject(concept.clone())
        };
        let escaped = markup::escaped(self.attr("escape")).map_err(problem)?;
        let mut value = self.part(escaped).map_err(problem)?.to_string();
        if let Some(next) = self.attr("continuedAt") {
            let tail = links.follow(&self.location, Some(next)).map_err(|reason| {
                crate::inline::finding_for_continuation(member, concept, &reason)
            })?;
            for part in tail {
                value.push_str(part.part(escaped).map_err(problem)?);
            }
        }
        Ok(if escaped {
            value
        } else {
            value.trim().to_owned()
        })
    }
}

pub(super) fn resolved(members: &[(&str, &str)]) -> (Vec<Scanned>, Vec<ValidationFinding>) {
    let mut other_ids = Vec::new();
    let mut fragments: Vec<_> = members
        .iter()
        .enumerate()
        .flat_map(|(index, (member, html))| scan_fragments(html, index, member, &mut other_ids))
        .collect();
    let mut links = Links::new();
    for id in &other_ids {
        links.other_id(id);
    }
    for part in &fragments {
        let next = part.attr("continuedAt");
        links.reference(next);
        if part.fragment.element_name == "ix:continuation"
            && let Some(id) = part.attr("id")
        {
            links.insert(id, part.location.clone(), next, part);
        }
    }
    // Resolve against the original buffers before trimming or joining any
    // part. A continuation can precede the fact or live in a different file.
    let mut findings = Vec::new();
    let values: Vec<_> = fragments
        .iter()
        .map(|part| {
            if part.fragment.element_name != "ix:nonNumeric" {
                return part.fragment.value.trim().to_owned();
            }
            match part.resolve(&links, members[part.location.member].0) {
                Ok(value) => value,
                Err(error) => {
                    findings.push(error);
                    String::new()
                }
            }
        })
        .collect();
    for (part, value) in fragments.iter_mut().zip(values) {
        part.fragment.value = value;
    }
    (fragments, findings)
}

#[must_use]
pub fn assemble(members: &[(&str, &str)]) -> CanonicalReport {
    let (fragments, findings) = resolved(members);
    let facts = fragments
        .into_iter()
        .filter(|item| {
            matches!(
                item.fragment.element_name.as_str(),
                "ix:nonNumeric" | "ix:nonFraction"
            )
        })
        .map(
            |Scanned {
                 fragment,
                 nil,
                 location,
                 ..
             }| Fact {
                nil,
                concept: fragment.fact_name.unwrap_or(fragment.element_name),
                context_ref: fragment.context_ref.unwrap_or_default(),
                unit_ref: fragment.unit_ref,
                decimals: fragment.decimals,
                value: if nil { String::new() } else { fragment.value },
                member: members[location.member].0.to_owned(),
                ..Fact::default()
            },
        )
        .collect();
    CanonicalReport {
        members: members.iter().map(|(name, _)| (*name).to_owned()).collect(),
        facts,
        findings,
    }
}

#[cfg(test)]
mod tests {
    use super::assemble;

    #[test]
    fn scanned_facts_carry_nil() -> anyhow::Result<()> {
        let html = r#"<html xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><ix:nonNumeric name="a" contextRef="c" xsi:nil="true"/>
            <ix:nonNumeric name="b" contextRef="c" xsi:nil="1"></ix:nonNumeric>
            <ix:nonNumeric name="c" contextRef="c" xsi:nil="false">text</ix:nonNumeric>
            <ix:nonNumeric name="d" contextRef="c"></ix:nonNumeric></html>"#;
        let facts = assemble(&[("member.htm", html)]).facts;
        let nil: Vec<_> = facts
            .iter()
            .map(|fact| (fact.concept.as_str(), fact.nil))
            .collect();
        anyhow::ensure!(nil == [("a", true), ("b", true), ("c", false), ("d", false)]);

        Ok(())
    }

    #[test]
    fn nil_respects_namespace_scope_in_loose_fragments() -> anyhow::Result<()> {
        let html = r#"<div xmlns:i="http://www.w3.org/2001/XMLSchema-instance" xmlns:e="urn:e">
            <ix:nonNumeric name="a" i:nil=" &#49; "/>
            <ix:nonNumeric name="b" e:nil="true"/>
            <ix:nonNumeric name="c" nil="true"/>
            <span xmlns:i="urn:other"><ix:nonNumeric name="d" i:nil="true"/></span>
            <ix:nonNumeric name="e" i:nil="true">not a value</ix:nonNumeric>
            <ix:nonNumeric name="f" xmlns:xsi="urn:other" xsi:nil="true"/>
        </div><ix:nonNumeric name="g" i:nil="true"/>"#;
        let facts = assemble(&[("member.htm", html)]).facts;
        let flags: Vec<_> = facts.iter().map(|fact| fact.nil).collect();
        anyhow::ensure!(
            facts
                .iter()
                .filter(|fact| fact.nil)
                .all(|fact| fact.value.is_empty())
        );
        anyhow::ensure!(
            flags == [true, false, false, false, true, false, false],
            "{flags:?}"
        );
        Ok(())
    }
}
