//! Canonical internal report model.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

/// An XML expanded name: an optional namespace URI and a local name.
///
/// The semantic identity of an XBRL element or `QName` value is independent of
/// the document prefix used to write it. [`ExpandedName::key`] and [`std::fmt::Display`]
/// render the canonical Clark-style form (`{namespace}local`, or bare `local`
/// when unqualified), which is the string stored in map keys and the context
/// model.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ExpandedName {
    pub namespace: Option<String>,
    pub local: String,
}

impl ExpandedName {
    /// Create a namespaced expanded name.
    #[must_use]
    pub fn new(namespace: impl Into<String>, local: impl Into<String>) -> Self {
        let namespace = namespace.into();
        Self {
            namespace: (!namespace.is_empty()).then_some(namespace),
            local: local.into(),
        }
    }

    /// Create an unqualified expanded name (no namespace).
    #[must_use]
    pub fn unqualified(local: impl Into<String>) -> Self {
        Self {
            namespace: None,
            local: local.into(),
        }
    }

    /// Return the canonical identity key: `{namespace}local`, or bare `local`
    /// when there is no namespace.
    #[must_use]
    pub fn key(&self) -> String {
        match &self.namespace {
            Some(namespace) => format!("{{{namespace}}}{}", self.local),
            None => self.local.clone(),
        }
    }
}

impl fmt::Display for ExpandedName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.namespace {
            Some(namespace) => write!(formatter, "{{{namespace}}}{}", self.local),
            None => formatter.write_str(&self.local),
        }
    }
}

impl FromStr for ExpandedName {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if let Some(rest) = value.strip_prefix('{') {
            let Some((namespace, local)) = rest.split_once('}') else {
                return Err(());
            };
            Ok(Self::new(namespace, local))
        } else {
            Ok(Self::unqualified(value))
        }
    }
}

impl Serialize for ExpandedName {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.key())
    }
}

impl<'de> Deserialize<'de> for ExpandedName {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::from_str(&value)
            .map_err(|()| serde::de::Error::custom("invalid expanded name: missing closing brace"))
    }
}

/// Sanitizes a value for use as a rule-ID component: ASCII alphanumerics
/// are uppercased, everything else becomes `_`. Shared so rule families
/// cannot drift apart with private duplicates.
#[must_use]
pub fn sanitize_rule_id_component(value: &str) -> String {
    value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Fact {
    pub concept: String,
    #[serde(alias = "context")]
    pub context_ref: String,
    pub unit_ref: Option<String>,
    pub decimals: Option<String>,
    pub value: String,
    #[serde(default)]
    pub member: String,
    /// The fact is `xsi:nil`: it was reported as having no value.
    ///
    /// `value` is empty for a nil fact, but an empty `value` alone does not
    /// mean nil. A rule that needs a reported value must test this flag.
    /// Omitted from JSON when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub nil: bool,
    /// The `xml:lang` in scope for a non-numeric fact, as written.
    ///
    /// `None` for numeric facts, for text with no language in scope, and for
    /// producers that do not track it. Language tags compare without regard
    /// to ASCII case. Whether the concept is a string (the only case where
    /// language is part of a fact's identity) is not known here. Omitted from
    /// JSON when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ValidationFinding {
    pub rule_id: String,
    pub severity: String,
    pub message: String,
    pub member: Option<String>,
    pub subject: Option<String>,
}

impl ValidationFinding {
    /// Create a baseline finding with no member or subject.
    pub fn new(
        rule_id: impl Into<String>,
        severity: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            rule_id: rule_id.into(),
            severity: severity.into(),
            message: message.into(),
            member: None,
            subject: None,
        }
    }

    /// Create a finding from a fact, using `fact.member` and `fact.concept`.
    pub fn for_fact(
        rule_id: impl Into<String>,
        severity: impl Into<String>,
        fact: &Fact,
        message: impl Into<String>,
    ) -> Self {
        Self {
            rule_id: rule_id.into(),
            severity: severity.into(),
            message: message.into(),
            member: Some(fact.member.clone()),
            subject: Some(fact.concept.clone()),
        }
    }

    /// Create a finding tied to a context, using `context_id` as the subject.
    pub fn for_context(
        rule_id: impl Into<String>,
        severity: impl Into<String>,
        context_id: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            rule_id: rule_id.into(),
            severity: severity.into(),
            message: message.into(),
            member: None,
            subject: Some(context_id.into()),
        }
    }

    /// Create a finding from a dimension-member pair.
    ///
    /// `dimension` maps to the `member` field; `member` maps to the `subject` field,
    /// matching the domain convention used in dimensional validation.
    pub fn for_dimension_member(
        rule_id: impl Into<String>,
        severity: impl Into<String>,
        dimension: impl Into<String>,
        member: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            rule_id: rule_id.into(),
            severity: severity.into(),
            message: message.into(),
            member: Some(dimension.into()),
            subject: Some(member.into()),
        }
    }

    /// Set the member field (builder-style).
    #[must_use]
    pub fn with_member(mut self, member: impl Into<String>) -> Self {
        self.member = Some(member.into());
        self
    }

    /// Set the subject field (builder-style).
    #[must_use]
    pub fn with_subject(mut self, subject: impl Into<String>) -> Self {
        self.subject = Some(subject.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Context as _;

    use super::*;

    #[test]
    fn new_sets_rule_id_severity_message_and_none_fields() {
        let finding = ValidationFinding::new("RULE-1", "error", "Something went wrong");

        assert_eq!(finding.rule_id, "RULE-1");
        assert_eq!(finding.severity, "error");
        assert_eq!(finding.message, "Something went wrong");
        assert_eq!(finding.member, None);
        assert_eq!(finding.subject, None);
    }

    #[test]
    fn for_fact_populates_member_and_subject_from_fact() {
        let fact = Fact {
            concept: "us-gaap:Revenue".to_string(),
            context_ref: "ctx-1".to_string(),
            unit_ref: None,
            decimals: None,
            value: "1000".to_string(),
            member: "member-a".to_string(),
            ..Fact::default()
        };

        let finding = ValidationFinding::for_fact("SEC.RULE", "error", &fact, "Negative value");

        assert_eq!(finding.rule_id, "SEC.RULE");
        assert_eq!(finding.severity, "error");
        assert_eq!(finding.message, "Negative value");
        assert_eq!(finding.member, Some("member-a".to_string()));
        assert_eq!(finding.subject, Some("us-gaap:Revenue".to_string()));
    }

    #[test]
    fn nil_and_language_are_absent_from_json_unless_set() -> anyhow::Result<()> {
        let plain = Fact {
            concept: "c".to_string(),
            ..Fact::default()
        };
        let json = serde_json::to_string(&plain).context("serialize")?;
        anyhow::ensure!(
            json == r#"{"concept":"c","context_ref":"","unit_ref":null,"decimals":null,"value":"","member":""}"#
        );
        anyhow::ensure!(serde_json::from_str::<Fact>(&json).context("deserialize")? == plain);

        let marked = Fact {
            nil: true,
            language: Some("fr".to_string()),
            ..plain
        };
        let json = serde_json::to_string(&marked).context("serialize")?;
        anyhow::ensure!(json.ends_with(r#""nil":true,"language":"fr"}"#), "{json}");
        anyhow::ensure!(serde_json::from_str::<Fact>(&json).context("deserialize")? == marked);

        Ok(())
    }

    #[test]
    fn for_context_sets_subject_to_context_id_and_none_member() {
        let finding =
            ValidationFinding::for_context("CTX.RULE", "warning", "ctx-1", "Missing entity");

        assert_eq!(finding.rule_id, "CTX.RULE");
        assert_eq!(finding.severity, "warning");
        assert_eq!(finding.message, "Missing entity");
        assert_eq!(finding.member, None);
        assert_eq!(finding.subject, Some("ctx-1".to_string()));
    }

    #[test]
    fn for_dimension_member_maps_dimension_to_member_and_member_to_subject() {
        let finding = ValidationFinding::for_dimension_member(
            "DIM.RULE",
            "error",
            "us-gaap:ScenarioAxis",
            "us-gaap:ActualMember",
            "Invalid member",
        );

        assert_eq!(finding.rule_id, "DIM.RULE");
        assert_eq!(finding.severity, "error");
        assert_eq!(finding.message, "Invalid member");
        assert_eq!(finding.member, Some("us-gaap:ScenarioAxis".to_string()));
        assert_eq!(finding.subject, Some("us-gaap:ActualMember".to_string()));
    }

    #[test]
    fn with_member_adds_member_to_new_finding() {
        let finding = ValidationFinding::new("RULE", "error", "msg").with_member("member-a");
        assert_eq!(finding.member, Some("member-a".to_string()));
        assert_eq!(finding.subject, None);
    }

    #[test]
    fn with_subject_adds_subject_to_new_finding() {
        let finding = ValidationFinding::new("RULE", "error", "msg").with_subject("ctx-1");
        assert_eq!(finding.member, None);
        assert_eq!(finding.subject, Some("ctx-1".to_string()));
    }

    #[test]
    fn with_member_and_subject_chain_on_new() {
        let finding = ValidationFinding::new("RULE", "error", "msg")
            .with_member("dim")
            .with_subject("subj");
        assert_eq!(finding.member, Some("dim".to_string()));
        assert_eq!(finding.subject, Some("subj".to_string()));
    }

    #[test]
    fn for_fact_with_empty_member_gives_some_empty_string() {
        let fact = Fact {
            concept: "us-gaap:Revenue".to_string(),
            context_ref: "ctx-1".to_string(),
            unit_ref: None,
            decimals: None,
            value: "1000".to_string(),
            member: String::new(),
            ..Fact::default()
        };

        let finding = ValidationFinding::for_fact("RULE", "error", &fact, "msg");

        // Empty member is still Some("") because it came from the fact field
        assert_eq!(finding.member, Some(String::new()));
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CanonicalReport {
    #[serde(default)]
    pub members: Vec<String>,
    #[serde(default)]
    pub facts: Vec<Fact>,
    #[serde(default)]
    pub findings: Vec<ValidationFinding>,
}

#[cfg(test)]
mod expanded_name_tests {
    use super::ExpandedName;

    #[test]
    fn equivalent_expanded_names_are_equal() {
        let from_schema = ExpandedName::new("http://example.com/demo", "ScenarioAxis");
        let from_instance = ExpandedName::new("http://example.com/demo", "ScenarioAxis");
        assert_eq!(from_schema, from_instance);
        assert_eq!(from_schema.key(), "{http://example.com/demo}ScenarioAxis");
        assert_eq!(from_schema.to_string(), from_schema.key());
    }

    #[test]
    fn same_local_different_namespace_is_unequal() {
        let demo = ExpandedName::new("http://example.com/demo", "ScenarioAxis");
        let other = ExpandedName::new("http://example.com/other", "ScenarioAxis");
        assert_ne!(demo, other);
        assert_ne!(demo.key(), other.key());
    }

    #[test]
    fn unqualified_is_distinct_from_namespaced() {
        let unqualified = ExpandedName::unqualified("ScenarioAxis");
        let namespaced = ExpandedName::new("http://example.com/demo", "ScenarioAxis");
        assert_ne!(unqualified, namespaced);
        assert_eq!(unqualified.key(), "ScenarioAxis");
        assert_eq!(unqualified.to_string(), "ScenarioAxis");
        assert_eq!(unqualified.namespace, None);
    }

    #[test]
    fn serde_round_trips_canonical_string() {
        let namespaced = ExpandedName::new("http://example.com/demo", "ScenarioAxis");
        let json = serde_json::to_string(&namespaced).expect("serialize");
        assert_eq!(json, "\"{http://example.com/demo}ScenarioAxis\"");
        let restored: ExpandedName = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(restored, namespaced);

        let unqualified = ExpandedName::unqualified("LocalOnly");
        let json = serde_json::to_string(&unqualified).expect("serialize");
        assert_eq!(json, "\"LocalOnly\"");
        let restored: ExpandedName = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(restored, unqualified);
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn empty_namespace_normalizes_to_unqualified() {
            let name = ExpandedName::new("", "Local");
            assert_eq!(name.namespace, None);
            assert_eq!(name.key(), "Local");
            assert_eq!(
                ExpandedName::new("", "Local").key(),
                ExpandedName::unqualified("Local").key()
            );
        }

        #[test]
        fn distinct_namespaces_with_the_same_local_name_differ() {
            let a = ExpandedName::new("https://example.com/a", "Axis").key();
            let b = ExpandedName::new("https://example.com/b", "Axis").key();
            assert_ne!(a, b);
        }
    }
}
