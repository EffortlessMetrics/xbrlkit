//! IXDS assembly from one or more inline members (folded from the former
//! `xbrlkit-ixds-assemble` package).

use crate::scan_inline_fragments;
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
            scan_inline_fragments(html)
                .into_iter()
                .filter(|fragment| {
                    matches!(
                        fragment.element_name.as_str(),
                        "ix:nonNumeric" | "ix:nonFraction"
                    )
                })
                .map(|fragment| Fact {
                    // The scanner does not resolve namespaces, so any prefix counts.
                    nil: fragment.attributes.iter().any(|(name, value)| {
                        name.rsplit(':').next() == Some("nil")
                            && matches!(value.trim(), "true" | "1")
                    }),
                    concept: fragment
                        .fact_name
                        .unwrap_or_else(|| fragment.element_name.clone()),
                    context_ref: fragment.context_ref.unwrap_or_default(),
                    unit_ref: fragment.unit_ref,
                    decimals: fragment.decimals,
                    value: fragment.value,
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
        let html = r#"<ix:nonNumeric name="a" contextRef="c" xsi:nil="true"/>
            <ix:nonNumeric name="b" contextRef="c" xsi:nil="1"></ix:nonNumeric>
            <ix:nonNumeric name="c" contextRef="c" xsi:nil="false">text</ix:nonNumeric>
            <ix:nonNumeric name="d" contextRef="c"></ix:nonNumeric>"#;
        let facts = assemble(&[("member.htm", html)]).facts;
        let nil: Vec<_> = facts
            .iter()
            .map(|fact| (fact.concept.as_str(), fact.nil))
            .collect();
        anyhow::ensure!(nil == [("a", true), ("b", true), ("c", false), ("d", false)]);

        Ok(())
    }
}
