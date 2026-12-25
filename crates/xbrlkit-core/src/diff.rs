//! Filing diff use case (folded from the former `xbrlkit-diff-run`).

use std::collections::BTreeSet;
use std::fmt::Write as _;
use xbrlkit_receipts::{Receipt, RunResult};
use xbrlkit_report_types::{CanonicalReport, Fact};

/// What makes two facts the same, in the order changes are listed.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct FactKey<'a> {
    concept: &'a str,
    context_ref: &'a str,
    unit_ref: Option<&'a str>,
    /// Lower case: language tags compare without regard to ASCII case.
    language: Option<String>,
    decimals: Option<&'a str>,
    nil: bool,
    value: &'a str,
}

impl<'a> FactKey<'a> {
    fn new(fact: &'a Fact) -> Self {
        Self {
            concept: &fact.concept,
            context_ref: &fact.context_ref,
            unit_ref: fact.unit_ref.as_deref(),
            language: fact.language.as_deref().map(str::to_ascii_lowercase),
            decimals: fact.decimals.as_deref(),
            nil: fact.nil,
            value: &fact.value,
        }
    }

    fn describe(&self, side: char) -> String {
        let mut line = format!("{side} {} context={:?}", self.concept, self.context_ref);
        for (name, value) in [
            ("unit", self.unit_ref),
            ("lang", self.language.as_deref()),
            ("decimals", self.decimals),
        ] {
            if let Some(value) = value {
                let _ = write!(line, " {name}={value:?}");
            }
        }
        if self.nil {
            line.push_str(" nil");
        } else {
            let _ = write!(line, " value={:?}", self.value);
        }
        line
    }
}

/// Lists the facts that only one of two reports has.
///
/// A line starting with `-` is a fact only `left` has and one starting with `+`
/// a fact only `right` has, so a changed fact gives one of each. The receipt is
/// a [`RunResult::Warning`] when there is any difference.
///
/// Facts are the same when concept, context id, unit id, decimals, language,
/// nil state and value are. The comparison is limited to that:
///
/// - Context and unit ids are compared as written, because a report does not
///   say what they stand for. A period, entity or measure redefined under the
///   same id is not detected, and an id that was only renamed shows as a
///   change. The receipt notes this.
/// - Exact duplicates within a report count once, and the member that holds a
///   fact is ignored.
/// - Findings are not compared.
#[must_use]
pub fn diff_reports(left: &CanonicalReport, right: &CanonicalReport) -> (Vec<String>, Receipt) {
    let left = left.facts.iter().map(FactKey::new).collect::<BTreeSet<_>>();
    let right = right
        .facts
        .iter()
        .map(FactKey::new)
        .collect::<BTreeSet<_>>();
    let changes = left
        .symmetric_difference(&right)
        .map(|key| key.describe(if left.contains(key) { '-' } else { '+' }))
        .collect::<Vec<_>>();
    let mut receipt = Receipt::new(
        "diff.report",
        "canonical-report",
        if changes.is_empty() {
            RunResult::Success
        } else {
            RunResult::Warning
        },
    );
    receipt.notes.push(
        "context and unit ids were compared as written; what they define was not compared"
            .to_string(),
    );
    (changes, receipt)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact() -> Fact {
        Fact {
            concept: "us-gaap:Revenues".to_string(),
            context_ref: "c1".to_string(),
            unit_ref: Some("usd".to_string()),
            decimals: Some("-6".to_string()),
            value: "1000".to_string(),
            ..Fact::default()
        }
    }

    fn diff(left: Vec<Fact>, right: Vec<Fact>) -> anyhow::Result<(Vec<String>, RunResult)> {
        let report = |facts| CanonicalReport {
            facts,
            ..CanonicalReport::default()
        };
        let (changes, receipt) = diff_reports(&report(left), &report(right));
        anyhow::ensure!(receipt.notes.len() == 1);
        Ok((changes, receipt.result))
    }

    #[test]
    fn a_change_in_any_part_of_a_fact_is_reported_with_its_side() -> anyhow::Result<()> {
        let old = r#"- us-gaap:Revenues context="c1" unit="usd" decimals="-6" value="1000""#;
        for (changed, new) in [
            (
                Fact {
                    unit_ref: Some("eur".to_string()),
                    ..fact()
                },
                r#"+ us-gaap:Revenues context="c1" unit="eur" decimals="-6" value="1000""#,
            ),
            (
                Fact {
                    decimals: Some("0".to_string()),
                    ..fact()
                },
                r#"+ us-gaap:Revenues context="c1" unit="usd" decimals="0" value="1000""#,
            ),
            (
                Fact {
                    decimals: None,
                    ..fact()
                },
                r#"+ us-gaap:Revenues context="c1" unit="usd" value="1000""#,
            ),
            (
                Fact {
                    nil: true,
                    value: String::new(),
                    ..fact()
                },
                r#"+ us-gaap:Revenues context="c1" unit="usd" decimals="-6" nil"#,
            ),
            (
                Fact {
                    language: Some("fr".to_string()),
                    ..fact()
                },
                r#"+ us-gaap:Revenues context="c1" unit="usd" lang="fr" decimals="-6" value="1000""#,
            ),
        ] {
            let (mut changes, result) = diff(vec![fact()], vec![changed])?;
            changes.sort_by_key(|line| line.starts_with('+'));
            anyhow::ensure!(changes == [old, new]);
            anyhow::ensure!(result == RunResult::Warning);
        }

        Ok(())
    }

    #[test]
    fn separators_inside_values_do_not_make_different_facts_equal() -> anyhow::Result<()> {
        let text = |context: &str, value: &str| Fact {
            concept: "c".to_string(),
            context_ref: context.to_string(),
            value: value.to_string(),
            ..Fact::default()
        };
        let (changes, _) = diff(vec![text("a", "b:c")], vec![text("a:b", "c")])?;
        anyhow::ensure!(changes.len() == 2);

        Ok(())
    }

    #[test]
    fn repeated_facts_other_members_and_language_case_are_no_change() -> anyhow::Result<()> {
        let french = |language: &str, member: &str| Fact {
            language: Some(language.to_string()),
            member: member.to_string(),
            ..fact()
        };
        anyhow::ensure!(
            diff(
                vec![french("fr-CA", "a.htm"), french("fr-CA", "a.htm")],
                vec![french("fr-ca", "b.htm")]
            )? == (Vec::new(), RunResult::Success)
        );

        Ok(())
    }
}
