//! CLI edge for xbrlkit.
#![allow(clippy::too_many_lines)]

use anyhow::Context;
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use xbrlkit_contexts::{Period, get_dimensional_members, parse_contexts};
use xbrlkit_profiles::{
    ProfileFiles, ProfilePack, load_profile_from_strs, load_profile_from_workspace,
};
use xbrlkit_report_types::ValidationFinding;
use xbrlkit_validation::validate_html_members;

#[derive(Debug, Parser)]
#[command(name = "xbrlkit")]
#[command(about = "Scenario-driven XBRL / EDGAR workspace CLI")]
struct Cli {
    /// Load profile packs from this directory tree instead of the packaged
    /// snapshot. Without it the binary always uses its packaged profile, so an
    /// installed CLI never depends on its build checkout.
    #[arg(long, global = true, value_name = "DIR")]
    profile_root: Option<PathBuf>,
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
    /// Run the integrated filing-validation pipeline on one report.
    ValidateFiling {
        #[arg(required = true)]
        report: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Load and display a filing submission's manifest and receipt.
    InspectSubmission {
        #[arg(required = true)]
        file: PathBuf,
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
        /// Allow the loader to fetch a remote taxonomy. Without this flag
        /// inspection is offline: local paths, cache and packaged content only.
        #[arg(long)]
        allow_network: bool,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let profile_root = cli.profile_root.as_deref();
    let exit_code = match cli.command {
        Command::ValidateFixture {
            profile,
            json,
            files,
        } => {
            let profile = load_profile(&profile, profile_root)?;
            let mut owned = Vec::<(String, String)>::new();
            for path in files {
                let html = xbrlkit_cli::corpus::read_to_string(&path)?;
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
                let (json_output, _) = xbrlkit_rs::export_json(&run.report)?;
                write_stdout(&json_output)?;
            } else {
                print_validation_summary(&profile, &run);
            }
            exit_code_from_findings(&run.report.findings)
        }
        Command::DescribeProfile { profile, json } => {
            let profile = load_profile(&profile, profile_root)?;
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
        Command::ValidateFiling { report, json } => {
            let report_text = xbrlkit_cli::corpus::read_to_string(&report)?;
            let report: xbrlkit_report_types::CanonicalReport =
                serde_json::from_str(&report_text).context("parsing canonical report JSON")?;
            let contexts = xbrlkit_contexts::ContextSet::new();
            let taxonomy = xbrlkit_taxonomy_types::DimensionTaxonomy::new();
            let profile = load_profile("sec/efm-77/opco", profile_root)?;
            let run = xbrlkit_rs::validate_filing(&report, &contexts, &taxonomy, &profile);
            if json {
                let json =
                    serde_json::to_string_pretty(&run.report).context("serializing report")?;
                write_stdout(&json)?;
            } else {
                println!("findings: {}", run.report.findings.len());
            }
            i32::from(run.report.findings.iter().any(|f| f.severity == "error"))
        }
        Command::InspectSubmission { file, json } => {
            let input = xbrlkit_cli::corpus::read_to_string(&file)?;
            match xbrlkit_rs::load_from_submission(&input) {
                Ok((manifest, receipt)) => {
                    if json {
                        let out = serde_json::json!({"manifest": manifest, "receipt": receipt});
                        write_stdout(
                            &serde_json::to_string_pretty(&out)
                                .context("serializing submission")?,
                        )?;
                    } else {
                        println!("accession: {}", manifest.filing.accession);
                        if let Some(cik) = &manifest.filing.cik {
                            println!("cik: {cik}");
                        }
                        if let Some(form) = &manifest.filing.form {
                            println!("form: {form}");
                        }
                        if let Some(period) = &manifest.filing.period_of_report {
                            println!("period: {period}");
                        }
                        if let Some(primary) = &manifest.primary_document {
                            println!("primary: {primary}");
                        }
                        println!("documents: {}", manifest.documents.len());
                        for d in &manifest.documents {
                            println!(
                                "  [{}] {} ({})",
                                d.sequence.unwrap_or(0),
                                d.filename,
                                d.kind
                            );
                        }
                        println!("receipt: {} / {:?}", receipt.kind, receipt.result);
                    }
                    0
                }
                Err(e) => {
                    eprintln!("error loading submission: {e}");
                    1
                }
            }
        }
        Command::InspectContexts { file, json } => {
            let xml = xbrlkit_cli::corpus::read_to_string(&file)?;
            match parse_contexts(&xml) {
                Ok(context_set) => {
                    if json {
                        let contexts: Vec<&xbrlkit_contexts::Context> =
                            context_set.iter().collect();
                        let json = serde_json::to_string_pretty(&contexts)
                            .context("serializing contexts")?;
                        write_stdout(&json)?;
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
        Command::InspectTaxonomy {
            entrypoint,
            json,
            allow_network,
        } => {
            let loader = if allow_network {
                taxonomy_loader::TaxonomyLoader::new()
            } else {
                taxonomy_loader::TaxonomyLoader::offline()
            };
            match loader.load(&entrypoint) {
                Ok(taxonomy) => {
                    if json {
                        let json = serde_json::to_string_pretty(&taxonomy)
                            .context("serializing taxonomy")?;
                        write_stdout(&json)?;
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

#[cfg(test)]
fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
}

fn load_profile(profile_id: &str, root: Option<&Path>) -> anyhow::Result<ProfilePack> {
    // Precedence: an explicit `--profile-root` wins; otherwise the packaged
    // snapshot is used. The build checkout is never consulted implicitly.
    if let Some(root) = root {
        let profile_dir = xbrlkit_profiles::profile_dir(root, profile_id);
        if !profile_dir.join("profile.yaml").exists() {
            anyhow::bail!(
                "profile pack {profile_id} not found under {}",
                root.display()
            );
        }
        return load_profile_from_workspace(root, profile_id)
            .with_context(|| format!("loading profile pack {profile_id} from {}", root.display()));
    }
    load_embedded_profile(profile_id).with_context(|| {
        format!("profile pack {profile_id} has no packaged snapshot (use --profile-root)")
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

/// Write to stdout, propagating broken-pipe/write failures instead of
/// panicking inside `println!`.
fn write_stdout(text: &str) -> anyhow::Result<()> {
    use std::io::Write as _;
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(text.as_bytes())
        .context("writing output to stdout")?;
    stdout.write_all(b"\n").context("writing output to stdout")
}

fn print_validation_summary(profile: &ProfilePack, run: &xbrlkit_validation::ValidationRun) {
    use std::fmt::Write as _;
    let mut summary = String::new();
    let _ = writeln!(summary, "profile: {}", profile.id);
    let _ = writeln!(summary, "members: {}", run.report.members.len());
    let _ = writeln!(summary, "facts: {}", run.report.facts.len());
    if run.report.findings.is_empty() {
        let _ = writeln!(summary, "findings: none");
    } else {
        for finding in &run.report.findings {
            let _ = writeln!(
                summary,
                "{} {} {}",
                finding.severity, finding.rule_id, finding.message
            );
        }
    }
    write_stdout(summary.trim_end()).expect("writing validation summary");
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
