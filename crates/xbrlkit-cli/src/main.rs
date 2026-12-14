//! CLI edge for xbrlkit.
#![allow(clippy::too_many_lines)]

use anyhow::Context;
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use validation_run::validate_html_members;
use xbrlkit_contexts::{Period, get_dimensional_members, parse_contexts};
use xbrlkit_profiles::{
    ProfileFiles, ProfilePack, load_profile_from_strs, load_profile_from_workspace,
};
use xbrlkit_report_types::ValidationFinding;

#[derive(Debug, Parser)]
#[command(name = "xbrlkit")]
#[command(about = "Scenario-driven XBRL / EDGAR workspace CLI")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Validate one or more HTML fixtures using the selected SEC profile pack.
    ValidateFixture {
        #[arg(long)]
        profile: String,
        #[arg(long)]
        json: bool,
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Print a quick profile summary.
    DescribeProfile {
        #[arg(long)]
        profile: String,
        #[arg(long)]
        json: bool,
    },
    /// Parse and display contexts from an XBRL instance document.
    InspectContexts {
        #[arg(required = true)]
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Load and display taxonomy structure from an XSD entrypoint.
    InspectTaxonomy {
        #[arg(required = true)]
        entrypoint: String,
        #[arg(long)]
        json: bool,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let exit_code = match cli.command {
        Command::ValidateFixture {
            profile,
            json,
            files,
        } => {
            let profile = load_profile(&profile)?;
            let mut owned = Vec::<(String, String)>::new();
            for path in files {
                let html = corpus_fs::read_to_string(&path)?;
                let name =
                    if let Some(file_name) = path.file_name().and_then(|value| value.to_str()) {
                        file_name.to_string()
                    } else {
                        path.to_string_lossy().into_owned()
                    };
                owned.push((name, html));
            }
            let members = owned
                .iter()
                .map(|(name, html)| (name.as_str(), html.as_str()))
                .collect::<Vec<_>>();
            let run = validate_html_members(&members, &profile);
            if json {
                let (json_output, _) = export_run::export_json(&run.report);
                println!("{}", render_json::format_json(&json_output));
            } else {
                print_validation_summary(&profile, &run);
            }
            exit_code_from_findings(&run.report.findings)
        }
        Command::DescribeProfile { profile, json } => {
            let profile = load_profile(&profile)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&profile).context("serializing profile json")?
                );
            } else {
                println!(
                    "{}",
                    serde_yaml::to_string(&profile).context("serializing profile yaml")?
                );
            }
            0
        }
        Command::InspectContexts { file, json } => {
            let xml = corpus_fs::read_to_string(&file)?;
            match parse_contexts(&xml) {
                Ok(context_set) => {
                    if json {
                        let contexts: Vec<&xbrlkit_contexts::Context> =
                            context_set.iter().collect();
                        println!("{}", serde_json::to_string_pretty(&contexts).unwrap());
                    } else {
                        println!("contexts: {}", context_set.len());
                        for context in context_set.iter() {
                            println!("\ncontext: {}", context.id);
                            println!(
                                "  entity: {} / {}",
                                context.entity.scheme, context.entity.value
                            );
                            match &context.period {
                                Period::Instant(date) => println!("  period: instant {date}"),
                                Period::Duration { start, end } => {
                                    println!("  period: {start} to {end}");
                                }
                                Period::Forever => println!("  period: forever"),
                            }
                            let dims = get_dimensional_members(context);
                            if !dims.is_empty() {
                                println!("  dimensions:");
                                for dim in dims {
                                    println!("    {} = {}", dim.dimension, dim.member);
                                }
                            }
                        }
                    }
                    0
                }
                Err(e) => {
                    eprintln!("error parsing contexts: {e}");
                    1
                }
            }
        }
        Command::InspectTaxonomy { entrypoint, json } => {
            match taxonomy_loader::load_taxonomy(&entrypoint) {
                Ok(taxonomy) => {
                    if json {
                        println!("{}", serde_json::to_string_pretty(&taxonomy).unwrap());
                    } else {
                        print_taxonomy_summary(&taxonomy);
                    }
                    0
                }
                Err(e) => {
                    eprintln!("error loading taxonomy: {e}");
                    1
                }
            }
        }
    };
    std::process::exit(exit_code)
}

fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
}

fn load_profile(profile_id: &str) -> anyhow::Result<ProfilePack> {
    let workspace_dir = xbrlkit_profiles::profile_dir(workspace_root(), profile_id);
    // Filesystem first: workspace checkouts and explicit profile directories
    // keep working exactly as before.
    if workspace_dir.join("profile.yaml").exists() {
        return load_profile_from_workspace(workspace_root(), profile_id);
    }
    // Installed environment: the binary runs outside any workspace checkout,
    // so fall back to the profile snapshot packaged inside this crate.
    load_embedded_profile(profile_id).with_context(|| {
        format!(
            "profile pack {profile_id} is not available outside a workspace checkout \
             (no {} and no packaged snapshot)",
            workspace_dir.display()
        )
    })
}

/// Profile packs shipped inside the CLI package so an installed binary works
/// without a workspace checkout. The snapshots mirror
/// `profiles/<id>/` at the workspace root; `embedded_profile_matches_workspace`
/// fails the build if they drift.
fn load_embedded_profile(profile_id: &str) -> anyhow::Result<ProfilePack> {
    const OPCO: ProfileFiles<'static> = ProfileFiles {
        profile_yaml: include_str!("../profiles/sec/efm-77/opco/profile.yaml"),
        inline_rules_yaml: include_str!("../profiles/sec/efm-77/opco/inline_rules.yaml"),
        accepted_taxonomies_yaml: include_str!(
            "../profiles/sec/efm-77/opco/accepted_taxonomies.yaml"
        ),
        edgartaxonomies_xml: include_str!("../profiles/sec/efm-77/opco/edgartaxonomies.xml"),
        required_facts_yaml: include_str!("../profiles/sec/efm-77/opco/required_facts.yaml"),
    };
    match profile_id {
        "sec/efm-77/opco" => load_profile_from_strs(&OPCO, profile_id),
        _ => anyhow::bail!("no packaged snapshot for profile pack {profile_id}"),
    }
}

fn print_validation_summary(profile: &ProfilePack, run: &validation_run::ValidationRun) {
    println!("profile: {}", profile.id);
    println!("members: {}", run.report.members.len());
    println!("facts: {}", run.report.facts.len());
    if run.report.findings.is_empty() {
        println!("findings: none");
    } else {
        for finding in &run.report.findings {
            println!(
                "{} {} {}",
                finding.severity, finding.rule_id, finding.message
            );
        }
    }
}

fn exit_code_from_findings(findings: &[ValidationFinding]) -> i32 {
    i32::from(findings.iter().any(|finding| finding.severity == "error"))
}

fn print_taxonomy_summary(taxonomy: &xbrlkit_taxonomy_types::DimensionTaxonomy) {
    println!("taxonomy summary:");
    println!("  hypercubes: {}", taxonomy.hypercubes.len());
    for (qname, hypercube) in &taxonomy.hypercubes {
        println!("    {} ({} dimensions)", qname, hypercube.dimensions.len());
        for (dim_qname, required) in &hypercube.dimensions {
            println!(
                "      - {} {}",
                dim_qname,
                if *required { "(required)" } else { "" }
            );
        }
    }

    println!("  dimensions: {}", taxonomy.dimensions.len());
    for qname in taxonomy.dimensions.keys() {
        println!("    {qname}");
    }

    println!("  domains: {}", taxonomy.domains.len());
    for (qname, domain) in &taxonomy.domains {
        println!("    {} ({} members)", qname, domain.members.len());
        for root in &domain.roots {
            println!("      - {root}");
        }
    }

    if !taxonomy.concept_hypercubes.is_empty() {
        println!(
            "  concept-hypercube associations: {}",
            taxonomy.concept_hypercubes.len()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{load_embedded_profile, workspace_root};
    use std::path::Path;

    /// The packaged profile snapshots must match the workspace sources.
    /// Skipped file-by-file when the workspace checkout is absent (e.g. when
    /// building from a published crate), where the snapshot is authoritative.
    #[test]
    fn embedded_profile_matches_workspace() {
        let cases = [
            "profile.yaml",
            "inline_rules.yaml",
            "accepted_taxonomies.yaml",
            "edgartaxonomies.xml",
            "required_facts.yaml",
        ];
        for name in cases {
            let workspace_path = workspace_root()
                .join("profiles")
                .join("sec")
                .join("efm-77")
                .join("opco")
                .join(name);
            if !workspace_path.exists() {
                continue;
            }
            let workspace_bytes = std::fs::read(&workspace_path).expect("read workspace profile");
            let packaged_path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("profiles")
                .join("sec")
                .join("efm-77")
                .join("opco")
                .join(name);
            let packaged_bytes = std::fs::read(&packaged_path).expect("read packaged profile");
            assert_eq!(
                workspace_bytes, packaged_bytes,
                "packaged snapshot {name} drifted from workspace source"
            );
        }
    }

    /// The embedded snapshot must assemble into the same pack as the
    /// filesystem loader produces.
    #[test]
    fn embedded_profile_loads_like_workspace() {
        if !workspace_root().join("profiles").exists() {
            return;
        }
        let from_files =
            xbrlkit_profiles::load_profile_from_workspace(workspace_root(), "sec/efm-77/opco")
                .expect("load workspace profile");
        let embedded = load_embedded_profile("sec/efm-77/opco").expect("load embedded profile");
        assert_eq!(from_files, embedded);
    }
}
