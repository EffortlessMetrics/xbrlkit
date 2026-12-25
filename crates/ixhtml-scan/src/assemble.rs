//! IXDS assembly from one or more inline members (folded from the former
//! `xbrlkit-ixds-assemble` package).

use crate::{Scanned, scan_fragments};
use xbrlkit_report_types::{CanonicalReport, Fact};

#[must_use]
pub fn assemble(members: &[(&str, &str)]) -> CanonicalReport {
    let member_names = members
        .iter()
        .map(|(name, _)| (*name).to_string())
        .collect::<Vec<_>>();
    let facts = members
        .iter()
        .flat_map(|(member, html)| {
            scan_fragments(html)
                .into_iter()
                .filter(|Scanned { fragment, .. }| {
                    matches!(
                        fragment.element_name.as_str(),
                        "ix:nonNumeric" | "ix:nonFraction"
                    )
                })
                .map(|Scanned { fragment, nil }| Fact {
                    nil,
                    concept: fragment
                        .fact_name
                        .unwrap_or_else(|| fragment.element_name.clone()),
                    context_ref: fragment.context_ref.unwrap_or_default(),
                    unit_ref: fragment.unit_ref,
                    decimals: fragment.decimals,
                    value: if nil { String::new() } else { fragment.value },
                    member: (*member).to_string(),
                    ..Fact::default()
                })
                .collect::<Vec<_>>()
        })
        .collect();
    CanonicalReport {
        members: member_names,
        facts,
        findings: Vec::new(),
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
