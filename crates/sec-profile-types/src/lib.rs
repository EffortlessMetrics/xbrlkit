//! SEC profile pack DTOs.
#![doc = include_str!("../MIGRATION.md")]

use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use xbrlkit_taxonomy_types::NamespaceMapping;

mod packaged;

pub use packaged::load_packaged_profile;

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
    /// See [`ProfilePack::required_fact_forms`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub required_fact_forms: BTreeMap<String, Vec<String>>,
}

/// A versioned set of filing rules.
///
/// Load one with [`load_packaged_profile`], [`load_profile_from_workspace`] or
/// [`load_profile_from_strs`]. The `Default` value has no rules: validating
/// with it does not check required facts, inline restrictions or taxonomy years.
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
    /// Optional form scope of entries in `required_facts`, as fact name to
    /// base form types (see [`base_form`]).
    ///
    /// A fact with no entry here is required on every form. The loader
    /// rejects a scope that could never apply: an entry for a fact that is not
    /// required, an empty form list, or a form the pack does not declare. Use
    /// [`ProfilePack::required_facts_for`] to evaluate it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub required_fact_forms: BTreeMap<String, Vec<String>>,
    /// Exact namespace URIs accepted for each prefix in `required_facts`.
    /// Older serialized packs still decode. Call
    /// [`Self::validate_required_fact_namespaces`] after decoding a pack directly.
    #[serde(default)]
    pub required_fact_namespaces: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub numeric_rules: Option<NumericRules>,
}

impl ProfilePack {
    /// Checks the full set of required facts, including form-scoped entries.
    /// Expanded `{namespace}local` and unqualified names need no prefix map.
    ///
    /// # Errors
    ///
    /// Returns the first prefixed requirement that cannot be resolved with
    /// the profile's own nonempty namespace lists, in profile order.
    pub fn validate_required_fact_namespaces(&self) -> anyhow::Result<()> {
        for name in &self.required_facts {
            if name.starts_with('{') {
                continue;
            }
            let Some((prefix, local)) = name.split_once(':') else {
                continue;
            };
            anyhow::ensure!(
                !prefix.is_empty()
                    && !local.is_empty()
                    && !local.contains(':')
                    && !name.contains(char::is_whitespace),
                "Incompatible profile '{}'. Expected prefix:local for required fact '{name}'",
                self.id
            );
            let valid = self
                .required_fact_namespaces
                .get(prefix)
                .is_some_and(|uris| {
                    !uris.is_empty()
                        && uris
                            .iter()
                            .all(|uri| !uri.is_empty() && !uri.contains(char::is_whitespace))
                });
            anyhow::ensure!(
                valid,
                "Incompatible profile '{}'. Required fact '{name}' needs a nonempty list of \
                 namespace URIs for prefix '{prefix}' under required_fact_namespaces in profile.yaml",
                self.id
            );
        }
        Ok(())
    }

    /// The facts required on a submission of type `form`, in profile order.
    ///
    /// `form` may be an amendment or transition variant. This says nothing
    /// about whether the pack supports the form at all: callers compare its
    /// [`base_form`] with `forms` themselves.
    pub fn required_facts_for(&self, form: &str) -> impl Iterator<Item = &str> {
        let form = base_form(form);
        self.required_facts
            .iter()
            .filter(move |fact| {
                self.required_fact_forms
                    .get(*fact)
                    .is_none_or(|forms| forms.contains(&form))
            })
            .map(String::as_str)
    }
}

/// The base type of an EDGAR form: upper case, without the `/A` amendment
/// suffix, and with the transition reports 10-KT and 10-QT mapped to 10-K and
/// 10-Q. Any other type, such as `NT 10-K`, is its own base form.
#[must_use]
pub fn base_form(form: &str) -> String {
    let form = form.trim().to_ascii_uppercase();
    match form.strip_suffix("/A").unwrap_or(&form) {
        "10-KT" => "10-K".to_string(),
        "10-QT" => "10-Q".to_string(),
        base => base.to_string(),
    }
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
/// them from `<root>/profiles/<id>/`; [`load_packaged_profile`] supplies them
/// via `include_str!` instead.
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
///
/// A legacy pack can still be read for migration. Call
/// [`ProfilePack::validate_required_fact_namespaces`] before applying its
/// required facts. The validation pipeline also checks borrowed packs.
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
    let required: RequiredFactsFile = if files.required_facts_yaml.trim().is_empty() {
        // The file is optional; absence (or an empty file) means no required
        // facts. Malformed content is still an error.
        RequiredFactsFile::default()
    } else {
        parse_yaml(files.required_facts_yaml, profile_id)?
    };
    profile.required_facts = required.required_facts;
    profile.required_fact_forms = required.required_fact_forms;
    for (fact, forms) in &profile.required_fact_forms {
        anyhow::ensure!(
            profile.required_facts.contains(fact),
            "profile {profile_id}: required_fact_forms names '{fact}', which is not a required fact"
        );
        anyhow::ensure!(
            !forms.is_empty(),
            "profile {profile_id}: required_fact_forms lists no form for '{fact}'"
        );
        for form in forms {
            anyhow::ensure!(
                !form.is_empty()
                    && *form == base_form(form)
                    && (profile.forms.is_empty() || profile.forms.contains(form)),
                "profile {profile_id}: required_fact_forms for '{fact}' names form '{form}', \
                 which is not a base form declared by the profile"
            );
        }
    }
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
    use anyhow::Context as _;

    use super::{
        ProfileFiles, ProfilePack, extract_attribute_values, load_profile_from_strs,
        load_profile_from_workspace,
    };
    use std::path::PathBuf;

    fn load(required_facts_yaml: &str) -> anyhow::Result<ProfilePack> {
        load_profile_from_strs(
            &ProfileFiles {
                profile_yaml: "{id: p, label: p, forms: [10-K, 10-Q, 8-K]}",
                inline_rules_yaml: "{}",
                accepted_taxonomies_yaml: "{}",
                edgartaxonomies_xml: "",
                required_facts_yaml,
            },
            "p",
        )
    }

    #[test]
    fn prefixed_requirements_need_complete_namespace_bindings() -> anyhow::Result<()> {
        let load = |metadata: &str, requirements: &str| {
            load_profile_from_strs(
                &ProfileFiles {
                    profile_yaml: &format!("id: p\nlabel: p\n{metadata}"),
                    inline_rules_yaml: "{}",
                    accepted_taxonomies_yaml: "years: [2024, 2025, 2026]",
                    edgartaxonomies_xml: "",
                    required_facts_yaml: requirements,
                },
                "p",
            )
        };
        for metadata in [
            "",
            "required_fact_namespaces: {}",
            "required_fact_namespaces: {other: [urn:other]}",
            "required_fact_namespaces: {dei: []}",
            "required_fact_namespaces: {dei: ['  ']}",
            "required_fact_namespaces: {dei: [urn:dei, '']}",
        ] {
            let raw = load(metadata, "required_facts: [dei:A, dei:B]")?;
            let error = raw
                .validate_required_fact_namespaces()
                .err()
                .context("incompatible pack passed preflight")?
                .to_string();
            anyhow::ensure!(
                error.contains("required_fact_namespaces") && error.contains("dei:A"),
                "{error}"
            );
        }
        let metadata = "required_fact_namespaces: {dei: [urn:dei]}";
        let error = load(metadata, "required_facts: [dei:A, fund:B]")?
            .validate_required_fact_namespaces()
            .err()
            .context("partially mapped pack passed preflight")?;
        anyhow::ensure!(error.to_string().contains("fund:B"), "{error}");
        load(metadata, "required_facts: [dei:A]")?.validate_required_fact_namespaces()?;
        load("", "required_facts: ['{urn:dei}A', B]")?.validate_required_fact_namespaces()?;
        load("", "")?.validate_required_fact_namespaces()?;
        Ok(())
    }

    #[test]
    fn required_facts_are_scoped_by_base_form() -> anyhow::Result<()> {
        let pack = load(
            "required_facts: [dei:A, dei:B, dei:C]\n\
             required_fact_forms: {dei:B: [10-K], dei:C: [10-K, 10-Q]}",
        )
        .context("loads")?;
        for (form, expected) in [
            ("10-K", &["dei:A", "dei:B", "dei:C"][..]),
            (" 10-kt/A", &["dei:A", "dei:B", "dei:C"]),
            ("10-QT", &["dei:A", "dei:C"]),
            ("8-K/A", &["dei:A"]),
            ("NT 10-K", &["dei:A"]),
        ] {
            anyhow::ensure!(
                pack.required_facts_for(form).collect::<Vec<_>>() == expected,
                "{form}"
            );
        }

        Ok(())
    }

    #[test]
    fn unscoped_packs_are_unchanged_in_every_representation() -> anyhow::Result<()> {
        let pack = load("required_facts: [dei:A]").context("loads")?;
        anyhow::ensure!(pack.required_facts_for("6-K").collect::<Vec<_>>() == ["dei:A"]);
        let yaml = serde_yaml::to_string(&pack).context("serializes")?;
        anyhow::ensure!(!yaml.contains("required_fact_forms"), "{yaml}");

        Ok(())
    }

    #[test]
    fn a_missing_form_list_does_not_permit_blank_scopes() -> anyhow::Result<()> {
        for form in ["", " ", " 10-K"] {
            let yaml =
                format!("required_facts: [dei:A]\nrequired_fact_forms: {{dei:A: [{form:?}]}}");
            let result = load_profile_from_strs(
                &ProfileFiles {
                    profile_yaml: "{id: p, label: p}",
                    inline_rules_yaml: "{}",
                    accepted_taxonomies_yaml: "{}",
                    edgartaxonomies_xml: "",
                    required_facts_yaml: &yaml,
                },
                "p",
            );
            let error = result.err().context("invalid fact scope loaded")?;
            anyhow::ensure!(error.to_string().contains("required_fact_forms"), "{error}");
        }
        Ok(())
    }

    #[test]
    fn scopes_that_can_never_apply_are_rejected() -> anyhow::Result<()> {
        for scope in [
            "{dei:Typo: [10-K]}",
            "{dei:A: []}",
            "{dei:A: [10K]}",
            "{dei:A: [10-K/A]}",
        ] {
            let yaml = format!("required_facts: [dei:A]\nrequired_fact_forms: {scope}");
            anyhow::ensure!(load(&yaml).is_err(), "{scope} must be rejected");
        }

        Ok(())
    }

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
