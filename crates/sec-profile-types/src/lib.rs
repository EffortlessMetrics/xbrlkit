//! SEC profile pack DTOs.

use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use xbrlkit_taxonomy_types::NamespaceMapping;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InlineRules {
    #[serde(default)]
    pub banned_elements: Vec<String>,
    #[serde(default)]
    pub banned_attributes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AcceptedTaxonomies {
    #[serde(default)]
    pub years: Vec<u16>,
    #[serde(default)]
    pub namespaces: Vec<NamespaceMapping>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RequiredFactsFile {
    #[serde(default)]
    pub required_facts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ProfilePack {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub forms: Vec<String>,
    #[serde(default)]
    pub enabled_rule_families: Vec<String>,
    #[serde(default)]
    pub inline_rules: InlineRules,
    #[serde(default)]
    pub accepted_taxonomies: AcceptedTaxonomies,
    #[serde(default)]
    pub standard_taxonomy_uris: Vec<String>,
    #[serde(default)]
    pub required_facts: Vec<String>,
    #[serde(default)]
    pub required_fact_namespaces: std::collections::BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub numeric_rules: Option<NumericRules>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NumericRules {
    #[serde(default)]
    pub negative_value_rules: NegativeValueRules,
    #[serde(default)]
    pub unit_rules: UnitRules,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NegativeValueRules {
    #[serde(default)]
    pub prohibited_concepts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UnitRules {
    #[serde(default)]
    pub monetary_concepts: Vec<String>,
    #[serde(default)]
    pub share_concepts: Vec<String>,
    #[serde(default)]
    pub pure_concepts: Vec<String>,
    #[serde(default)]
    pub per_share_concepts: Vec<String>,
}

/// The five profile-pack documents, as strings. Filesystem loading reads
/// them from `<root>/profiles/<id>/`; packaged environments (installed CLI)
/// supply them via `include_str!` instead.
pub struct ProfileFiles<'a> {
    pub profile_yaml: &'a str,
    pub inline_rules_yaml: &'a str,
    pub accepted_taxonomies_yaml: &'a str,
    pub edgartaxonomies_xml: &'a str,
    pub required_facts_yaml: &'a str,
}

/// Assembles a [`ProfilePack`] from already-loaded documents. Single
/// implementation behind both the workspace-file loader and embedded
/// (packaged) loading, so the two paths cannot drift in behavior.
pub fn load_profile_from_strs(
    files: &ProfileFiles<'_>,
    profile_id: &str,
) -> anyhow::Result<ProfilePack> {
    let mut profile: ProfilePack = serde_yaml::from_str(files.profile_yaml)
        .with_context(|| format!("parsing {profile_id}"))?;
    profile.inline_rules = parse_yaml(files.inline_rules_yaml, profile_id)?;
    profile.accepted_taxonomies = parse_yaml(files.accepted_taxonomies_yaml, profile_id)?;
    profile.standard_taxonomy_uris =
        extract_attribute_values(files.edgartaxonomies_xml, "namespace");
    profile.required_facts = if files.required_facts_yaml.trim().is_empty() {
        // The file is optional; absence (or an empty file) means no required
        // facts. Malformed content is still an error.
        Vec::new()
    } else {
        parse_yaml::<RequiredFactsFile>(files.required_facts_yaml, profile_id)?.required_facts
    };
    Ok(profile)
}

/// Load a profile pack and its supporting files from a workspace.
///
/// # Errors
///
/// Returns an error if the profile, inline-rules, accepted-taxonomies, or
/// standard-taxonomy files cannot be read or parsed. `required_facts.yaml` is
/// optional: a profile without it yields an empty required-facts list, and
/// other read failures still error.
pub fn load_profile_from_workspace(root: &Path, profile_id: &str) -> anyhow::Result<ProfilePack> {
    let profile_dir = profile_dir(root, profile_id);
    let read = |name: &str| {
        std::fs::read_to_string(profile_dir.join(name))
            .with_context(|| format!("reading profile pack {profile_id}"))
    };
    let profile_yaml = read("profile.yaml")?;
    let inline_rules_yaml = read("inline_rules.yaml")?;
    let accepted_taxonomies_yaml = read("accepted_taxonomies.yaml")?;
    let edgartaxonomies_xml = read("edgartaxonomies.xml")?;
    let required_facts_yaml = match std::fs::read_to_string(profile_dir.join("required_facts.yaml"))
    {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("reading profile pack {profile_id} required_facts.yaml"));
        }
    };
    load_profile_from_strs(
        &ProfileFiles {
            profile_yaml: &profile_yaml,
            inline_rules_yaml: &inline_rules_yaml,
            accepted_taxonomies_yaml: &accepted_taxonomies_yaml,
            edgartaxonomies_xml: &edgartaxonomies_xml,
            required_facts_yaml: &required_facts_yaml,
        },
        profile_id,
    )
}

#[must_use]
pub fn profile_dir(root: &Path, profile_id: &str) -> PathBuf {
    let mut dir = root.join("profiles");
    for component in profile_id.split('/') {
        dir.push(component);
    }
    dir
}

fn parse_yaml<T>(text: &str, origin: &str) -> anyhow::Result<T>
where
    T: for<'de> Deserialize<'de> + Default,
{
    serde_yaml::from_str(text).with_context(|| format!("parsing {origin}"))
}

fn extract_attribute_values(xml: &str, attribute: &str) -> Vec<String> {
    let needle = format!("{attribute}=\"");
    let mut values = Vec::new();
    let mut remainder = xml;
    while let Some(start) = remainder.find(&needle) {
        let value_start = start + needle.len();
        remainder = &remainder[value_start..];
        let Some(end) = remainder.find('"') else {
            break;
        };
        values.push(remainder[..end].to_string());
        remainder = &remainder[end + 1..];
    }
    values
}

#[cfg(test)]
mod tests {
    use super::{extract_attribute_values, load_profile_from_workspace};
    use std::path::PathBuf;

    #[test]
    fn load_profile_pack_from_workspace() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let workspace_root = manifest_dir
            .parent()
            .and_then(|path| path.parent())
            .expect("workspace root");
        let profile = load_profile_from_workspace(workspace_root, "sec/efm-77/opco")
            .expect("profile pack should load");

        assert_eq!(profile.id, "sec/efm-77/opco");
        assert!(
            profile
                .inline_rules
                .banned_elements
                .contains(&"ix:fraction".to_string())
        );
        assert!(
            profile
                .accepted_taxonomies
                .namespaces
                .iter()
                .any(|namespace| namespace.prefix == "dei")
        );
        assert!(
            profile
                .standard_taxonomy_uris
                .iter()
                .any(|uri| uri.contains("/dei/2025/"))
        );
    }

    #[test]
    fn extracts_attribute_values_from_simple_xml() {
        let xml = r#"<root><node namespace="alpha" /><node namespace="beta" /></root>"#;

        assert_eq!(
            extract_attribute_values(xml, "namespace"),
            vec!["alpha".to_string(), "beta".to_string()]
        );
    }
}
