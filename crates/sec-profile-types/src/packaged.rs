//! Profile packs shipped inside this package, so that a consumer without a
//! workspace checkout can load one.

use crate::{ProfileFiles, ProfilePack, load_profile_from_strs};

/// The packaged copy of `profiles/sec/efm-77/opco/` at the workspace root.
const OPCO: ProfileFiles<'static> = ProfileFiles {
    profile_yaml: include_str!("../profiles/sec/efm-77/opco/profile.yaml"),
    inline_rules_yaml: include_str!("../profiles/sec/efm-77/opco/inline_rules.yaml"),
    accepted_taxonomies_yaml: include_str!("../profiles/sec/efm-77/opco/accepted_taxonomies.yaml"),
    edgartaxonomies_xml: include_str!("../profiles/sec/efm-77/opco/edgartaxonomies.xml"),
    required_facts_yaml: include_str!("../profiles/sec/efm-77/opco/required_facts.yaml"),
};

/// Loads a profile pack that ships with this crate.
///
/// The only packaged pack is `sec/efm-77/opco`, the SEC operating-company
/// profile. It is fixed when the crate is published; use
/// [`load_profile_from_workspace`](crate::load_profile_from_workspace) or
/// [`load_profile_from_strs`] for any other pack or a changed one.
///
/// # Errors
///
/// Returns an error when no pack with this id is packaged.
pub fn load_packaged_profile(profile_id: &str) -> anyhow::Result<ProfilePack> {
    match profile_id {
        "sec/efm-77/opco" => load_profile_from_strs(&OPCO, profile_id),
        _ => anyhow::bail!("no packaged snapshot for profile pack {profile_id}"),
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Context as _;

    use super::load_packaged_profile;
    use std::path::Path;

    const OPCO_ID: &str = "sec/efm-77/opco";

    #[test]
    fn only_packaged_ids_load() -> anyhow::Result<()> {
        let profile = load_packaged_profile(OPCO_ID).context("packaged profile loads")?;
        anyhow::ensure!(profile.id == OPCO_ID);
        for list in [
            &profile.required_facts,
            &profile.inline_rules.banned_elements,
            &profile.standard_taxonomy_uris,
        ] {
            anyhow::ensure!(!list.is_empty(), "{profile:?}");
        }

        let error = load_packaged_profile("sec/efm-77/other")
            .err()
            .context("not packaged")?;
        anyhow::ensure!(error.to_string().contains("sec/efm-77/other"), "{error}");

        Ok(())
    }

    /// The packaged copies must match the workspace sources. In a published
    /// crate there are none, and the packaged copy is authoritative.
    #[test]
    fn packaged_profile_matches_workspace() -> anyhow::Result<()> {
        let package = Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace = package.join("../..");
        if !workspace.join("profiles").exists() {
            return Ok(());
        }
        for name in [
            "profile.yaml",
            "inline_rules.yaml",
            "accepted_taxonomies.yaml",
            "edgartaxonomies.xml",
            "required_facts.yaml",
        ] {
            let read = |root: &Path| {
                std::fs::read(root.join("profiles").join(OPCO_ID).join(name))
                    .with_context(|| format!("reading {} {name}", root.display()))
            };
            anyhow::ensure!(
                read(&workspace)? == read(package)?,
                "packaged {name} drifted from the workspace source"
            );
        }
        anyhow::ensure!(
            crate::load_profile_from_workspace(&workspace, OPCO_ID).context("workspace profile")?
                == load_packaged_profile(OPCO_ID).context("packaged profile")?
        );

        Ok(())
    }
}
