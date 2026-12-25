//! CLI edge for xbrlkit.
#![allow(clippy::too_many_lines)]

use anyhow::Context;
use clap::{Parser, Subcommand};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use xbrlkit_contexts::{Period, get_dimensional_members, parse_contexts};
use xbrlkit_profiles::{
    ProfileFiles, ProfilePack, load_profile_from_strs, load_profile_from_workspace,
};
use xbrlkit_report_types::ValidationFinding;
use xbrlkit_validation::validate_html_members;

const EXIT_CODES: &str = "\
Exit codes:
  0  Completed without error-severity findings (warnings do not change the code)
  1  Validation reported at least one error-severity finding, including an
     unresolved taxonomy
  2  No result: invalid arguments, an unreadable, malformed or unsupported
     input, a profile that cannot be loaded, or output that cannot be written";

/// Exit code for a run that could not produce a result; see [`EXIT_CODES`].
const EXIT_UNUSABLE: u8 = 2;

#[derive(Debug, Parser)]
#[command(name = "xbrlkit")]
#[command(about = "Scenario-driven XBRL / EDGAR workspace CLI", after_help = EXIT_CODES)]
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
    #[command(after_help = EXIT_CODES)]
    ValidateFixture {
        #[arg(long)]
        profile: String,
        #[arg(long)]
        json: bool,
        /// Members to validate together. Each is reported by its file name, or
        /// by its path as given when several members share that file name.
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
    /// Run the integrated filing-validation pipeline on one complete SEC submission.
    #[command(after_help = EXIT_CODES)]
    ValidateFiling {
        #[arg(required = true)]
        submission: PathBuf,
        /// Profile pack id. The packaged snapshot is used unless
        /// `--profile-root` is also given.
        #[arg(long, default_value = "sec/efm-77/opco")]
        profile: String,
        /// Directory holding the pinned, SHA-256 keyed taxonomy cache. Without
        /// it dimensional checks are skipped and validation reports an error.
        #[arg(long, value_name = "DIR")]
        taxonomy_cache: Option<PathBuf>,
        /// Allow fetching taxonomy documents that are missing from the cache.
        #[arg(long)]
        allow_network: bool,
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
        /// Cache directory for remote taxonomy documents. With
        /// `--allow-network` this pins what the loader fetches; without it the
        /// loader resolves only documents already in the cache.
        #[arg(long, value_name = "DIR")]
        cache: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("Error: {error:?}");
            ExitCode::from(EXIT_UNUSABLE)
        }
    }
}

fn run(cli: Cli) -> anyhow::Result<u8> {
    let profile_root = cli.profile_root.as_deref();
    let exit_code = match cli.command {
        Command::ValidateFixture {
            profile,
            json,
            files,
        } => {
            let profile = load_profile(&profile, profile_root)?;
            let mut owned = Vec::<(String, String)>::new();
            for (path, name) in files.iter().zip(member_names(&files)) {
                owned.push((name, xbrlkit_cli::corpus::read_to_string(path)?));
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
                write_stdout(validation_summary(&profile, &run).trim_end())?;
            }
            exit_code_from_findings(&run.report.findings)
        }
        Command::DescribeProfile { profile, json } => {
            let profile = load_profile(&profile, profile_root)?;
            if json {
                write_stdout(
                    &serde_json::to_string_pretty(&profile).context("serializing profile json")?,
                )?;
            } else {
                write_stdout(
                    &serde_yaml::to_string(&profile).context("serializing profile yaml")?,
                )?;
            }
            0
        }
        Command::ValidateFiling {
            submission,
            profile,
            taxonomy_cache,
            allow_network,
            json,
        } => validate_filing_command(
            &submission,
            &profile,
            profile_root,
            taxonomy_cache.as_deref(),
            allow_network,
            json,
        )?,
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
                        let mut out = String::new();
                        let _ = writeln!(out, "accession: {}", manifest.filing.accession);
                        if let Some(cik) = &manifest.filing.cik {
                            let _ = writeln!(out, "cik: {cik}");
                        }
                        if let Some(form) = &manifest.filing.form {
                            let _ = writeln!(out, "form: {form}");
                        }
                        if let Some(period) = &manifest.filing.period_of_report {
                            let _ = writeln!(out, "period: {period}");
                        }
                        if let Some(primary) = &manifest.primary_document {
                            let _ = writeln!(out, "primary: {primary}");
                        }
                        let _ = writeln!(out, "documents: {}", manifest.documents.len());
                        for d in &manifest.documents {
                            let _ = writeln!(
                                out,
                                "  [{}] {} ({})",
                                d.sequence.unwrap_or(0),
                                d.filename,
                                d.kind
                            );
                        }
                        let _ = writeln!(out, "receipt: {} / {:?}", receipt.kind, receipt.result);
                        write_stdout(out.trim_end())?;
                    }
                    0
                }
                Err(e) => {
                    eprintln!("error loading submission: {e}");
                    EXIT_UNUSABLE
                }
            }
        }
        Command::InspectContexts { file, json } => {
            let xml = xbrlkit_cli::corpus::read_to_string(&file)?;
            match parse_contexts(&xml) {
                Ok(context_set) if context_set.is_empty() && !has_xbrl_content(&xml) => {
                    eprintln!(
                        "error: unsupported input: {} is not an XBRL instance or Inline XBRL document",
                        file.display()
                    );
                    EXIT_UNUSABLE
                }
                Ok(context_set) => {
                    if json {
                        let contexts: Vec<&xbrlkit_contexts::Context> =
                            context_set.iter().collect();
                        let json = serde_json::to_string_pretty(&contexts)
                            .context("serializing contexts")?;
                        write_stdout(&json)?;
                    } else {
                        let mut out = String::new();
                        let _ = writeln!(out, "contexts: {}", context_set.len());
                        for context in context_set.iter() {
                            let _ = writeln!(out, "\ncontext: {}", context.id);
                            let _ = writeln!(
                                out,
                                "  entity: {} / {}",
                                context.entity.scheme, context.entity.value
                            );
                            match &context.period {
                                Period::Instant(date) => {
                                    let _ = writeln!(out, "  period: instant {date}");
                                }
                                Period::Duration { start, end } => {
                                    let _ = writeln!(out, "  period: {start} to {end}");
                                }
                                Period::Forever => {
                                    let _ = writeln!(out, "  period: forever");
                                }
                            }
                            let dims = get_dimensional_members(context);
                            if !dims.is_empty() {
                                let _ = writeln!(out, "  dimensions:");
                                for dim in dims {
                                    let _ = writeln!(out, "    {} = {}", dim.dimension, dim.member);
                                }
                            }
                        }
                        write_stdout(out.trim_end())?;
                    }
                    0
                }
                Err(e) => {
                    eprintln!("error parsing contexts: {e}");
                    EXIT_UNUSABLE
                }
            }
        }
        Command::InspectTaxonomy {
            entrypoint,
            json,
            allow_network,
            cache,
        } => {
            let loader = match (allow_network, cache) {
                (true, Some(dir)) => taxonomy_loader::TaxonomyLoader::with_cache_dir(dir),
                (true, None) => taxonomy_loader::TaxonomyLoader::new(),
                (false, Some(dir)) => taxonomy_loader::TaxonomyLoader::offline_with_cache_dir(dir),
                (false, None) => taxonomy_loader::TaxonomyLoader::offline(),
            };
            match loader.load(&entrypoint) {
                Ok(taxonomy) => {
                    if json {
                        let json = serde_json::to_string_pretty(&taxonomy)
                            .context("serializing taxonomy")?;
                        write_stdout(&json)?;
                    } else {
                        write_stdout(taxonomy_summary(&taxonomy).trim_end())?;
                    }
                    0
                }
                Err(e) => {
                    eprintln!("error loading taxonomy: {e}");
                    EXIT_UNUSABLE
                }
            }
        }
    };
    Ok(exit_code)
}

/// Report names of the members: the file name, or the path as given when another
/// member has the same file name, so every fact and finding stays attributable.
fn member_names(files: &[PathBuf]) -> Vec<String> {
    let shares_file_name = |path: &Path| {
        files
            .iter()
            .filter(|other| other.file_name() == path.file_name())
            .count()
            > 1
    };
    files
        .iter()
        .map(
            |path| match path.file_name().and_then(|value| value.to_str()) {
                Some(file_name) if !shares_file_name(path) => file_name.to_string(),
                _ => path.to_string_lossy().into_owned(),
            },
        )
        .collect()
}

/// Whether the document has any element from the XBRL instance namespace or an
/// Inline XBRL namespace. An Inline XBRL member may hold facts only, with its
/// contexts in a sibling member, so an empty context set alone is not an error.
fn has_xbrl_content(xml: &str) -> bool {
    roxmltree::Document::parse(xml).is_ok_and(|document| {
        document.descendants().any(|node| {
            matches!(
                node.tag_name().namespace(),
                Some(
                    "http://www.xbrl.org/2003/instance"
                        | "http://www.xbrl.org/2008/inlineXBRL"
                        | "http://www.xbrl.org/2013/inlineXBRL"
                )
            )
        })
    })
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

/// Writes one line of output, propagating write failures instead of panicking
/// as `println!` does.
///
/// A reader that stopped early, such as `| head`, is not a failure: the run
/// still ends with the exit code of its result.
fn write_stdout(text: &str) -> anyhow::Result<()> {
    use std::io::Write as _;
    let mut stdout = std::io::stdout().lock();
    match writeln!(stdout, "{text}").and_then(|()| stdout.flush()) {
        Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => {
            Err(error).context("writing output to stdout")
        }
        _ => Ok(()),
    }
}

/// Validates one complete SEC submission end to end.
///
/// The submission is the input contract: header identity, the primary inline
/// member and its `<TEXT>` payload. A prebuilt report JSON is rejected as
/// unsupported because contexts, units and the inline source cannot be
/// reconstructed from it.
fn validate_filing_command(
    submission: &Path,
    profile_id: &str,
    profile_root: Option<&Path>,
    taxonomy_cache: Option<&Path>,
    allow_network: bool,
    json: bool,
) -> anyhow::Result<u8> {
    let input = xbrlkit_cli::corpus::read_to_string(submission)?;
    let profile = load_profile(profile_id, profile_root)?;
    let assembly = match xbrlkit_rs::assemble_submission(&input) {
        Ok(assembly) => assembly,
        Err(error) => {
            eprintln!("error: {error}");
            return Ok(EXIT_UNUSABLE);
        }
    };
    let mut report = assembly.report();
    let taxonomy = resolve_filing_taxonomy(&assembly, taxonomy_cache, allow_network, &mut report);
    let header = assembly.manifest.filing.header();
    let run = xbrlkit_validation::validate_filing(
        &xbrlkit_validation::FilingRunInput::new(
            &report,
            &assembly.inline.contexts,
            &assembly.inline.units,
            &taxonomy,
            &profile,
            &[&assembly.inline],
        )
        .with_header(&header),
    );

    let payload_sha256 = {
        use sha2::Digest as _;
        format!("{:x}", sha2::Sha256::digest(assembly.source.as_bytes()))
    };

    if json {
        let output = serde_json::json!({
            "manifest": &assembly.manifest,
            "report": &run.report,
            "receipt": &run.receipt,
            "inline": {
                "primary": assembly.primary_member(),
                "payload_bytes": assembly.source.len(),
                "payload_sha256": payload_sha256,
                "contexts": assembly.inline.contexts.len(),
                "units": assembly.inline.units.len(),
                "hidden_facts": assembly.inline.facts.iter().filter(|fact| fact.hidden).count(),
                "element_counts": &assembly.inline.element_counts,
            },
        });
        write_stdout(&serde_json::to_string_pretty(&output).context("serializing filing run")?)?;
    } else {
        let mut out = String::new();
        let errors = run
            .report
            .findings
            .iter()
            .filter(|finding| finding.severity == "error")
            .count();
        let warnings = run
            .report
            .findings
            .iter()
            .filter(|finding| finding.severity == "warning")
            .count();
        let _ = writeln!(out, "profile: {}", profile.id);
        let _ = writeln!(out, "accession: {}", assembly.manifest.filing.accession);
        if let Some(form) = &assembly.manifest.filing.form {
            let _ = writeln!(out, "form: {form}");
        }
        if let Some(period) = &assembly.manifest.filing.period_of_report {
            let _ = writeln!(out, "period: {period}");
        }
        let _ = writeln!(out, "primary: {}", assembly.primary_member());
        let _ = writeln!(
            out,
            "payload: {} bytes sha256:{}",
            assembly.source.len(),
            payload_sha256
        );
        let _ = writeln!(out, "documents: {}", assembly.manifest.documents.len());
        let _ = writeln!(out, "facts: {}", run.report.facts.len());
        let _ = writeln!(out, "contexts: {}", assembly.inline.contexts.len());
        let _ = writeln!(out, "units: {}", assembly.inline.units.len());
        let _ = writeln!(
            out,
            "findings: {} (errors: {errors}, warnings: {warnings})",
            run.report.findings.len()
        );
        for finding in &run.report.findings {
            let _ = writeln!(
                out,
                "{} {} {}",
                finding.severity, finding.rule_id, finding.message
            );
        }
        let _ = writeln!(
            out,
            "receipt: {} / {:?}",
            run.receipt.kind, run.receipt.result
        );
        write_stdout(out.trim_end())?;
    }

    Ok(exit_code_from_result(run.receipt.result))
}

/// Resolves the filing's taxonomy from the pinned cache.
///
/// The submission's own schema and linkbase documents are staged into a
/// throwaway directory so the relative references inside the extension schema
/// resolve, while the pinned cache stays read-only: an acceptance run must be
/// able to validate against a corpus it cannot write to. Any failure is
/// recorded on the report as an error instead of silently validating against
/// an empty taxonomy.
fn resolve_filing_taxonomy(
    assembly: &xbrlkit_rs::SubmissionAssembly,
    cache: Option<&Path>,
    allow_network: bool,
    report: &mut xbrlkit_report_types::CanonicalReport,
) -> xbrlkit_taxonomy_types::DimensionTaxonomy {
    use std::io::Write as _;

    fn unresolved(
        report: &mut xbrlkit_report_types::CanonicalReport,
        message: String,
    ) -> xbrlkit_taxonomy_types::DimensionTaxonomy {
        report.findings.push(ValidationFinding::new(
            "XBRL.TAXONOMY.UNRESOLVED",
            "error",
            message,
        ));
        xbrlkit_taxonomy_types::DimensionTaxonomy::new()
    }

    let Some(cache_dir) = cache else {
        return unresolved(
            report,
            "No --taxonomy-cache supplied; dimensional checks were skipped".to_string(),
        );
    };
    let staged = match tempfile::Builder::new()
        .prefix("xbrlkit-taxonomy-")
        .tempdir()
    {
        Ok(staged) => staged,
        Err(error) => {
            return unresolved(
                report,
                // The full error names a random temporary path.
                format!("could not create a staging directory: {}", error.kind()),
            );
        }
    };
    let entry_dir = staged.path();
    for document in assembly.taxonomy_documents() {
        let Some(text) = document.content() else {
            continue;
        };
        if !is_taxonomy_basename(&document.filename) {
            return unresolved(
                report,
                format!("Unsupported taxonomy document name {:?}", document.filename),
            );
        }
        let path = entry_dir.join(&document.filename);
        if let Err(error) =
            std::fs::File::create_new(path).and_then(|mut file| file.write_all(text.as_bytes()))
        {
            return unresolved(
                report,
                format!("could not stage {:?}: {error}", document.filename),
            );
        }
    }
    let [href] = assembly.schema_refs() else {
        return unresolved(
            report,
            "Primary member must declare exactly one taxonomy schema".to_string(),
        );
    };
    // Match the declared document, never a different schema from the submission.
    // Both pinned filings declare a submission-relative, single-file entrypoint.
    if !is_taxonomy_basename(href)
        || !assembly
            .taxonomy_documents()
            .any(|document| &document.filename == href)
    {
        return unresolved(
            report,
            format!(
                "Primary member declares schema {href:?}, but the submission does not provide it"
            ),
        );
    }
    let entrypoint = entry_dir.join(href);
    let loader = if allow_network {
        taxonomy_loader::TaxonomyLoader::with_cache_dir(cache_dir)
    } else {
        taxonomy_loader::TaxonomyLoader::offline_with_cache_dir(cache_dir)
    };
    match loader.load(&entrypoint.to_string_lossy()) {
        Ok(taxonomy) => taxonomy,
        Err(error) => unresolved(
            report,
            format!(
                "Taxonomy {href} could not be resolved: {}",
                without_staging_dir(&error.to_string(), entry_dir)
            ),
        ),
    }
}

/// Rewrites staged paths in a loader message as submission-relative names, so
/// the report stays deterministic and does not disclose the local directory.
fn without_staging_dir(message: &str, staging_dir: &Path) -> String {
    let dir = staging_dir.to_string_lossy();
    message
        .replace(&format!("{dir}/"), "")
        .replace(&format!("{dir}\\"), "")
        .replace(&*dir, "the submission")
}

/// This filing lane stages flat EDGAR attachment names, not filesystem paths.
fn is_taxonomy_basename(name: &str) -> bool {
    name.as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        && !name.ends_with('.')
}

fn exit_code_from_result(result: xbrlkit_rs::RunResult) -> u8 {
    match result {
        xbrlkit_rs::RunResult::Error => 1,
        xbrlkit_rs::RunResult::Success | xbrlkit_rs::RunResult::Warning => 0,
    }
}

fn validation_summary(profile: &ProfilePack, run: &xbrlkit_validation::ValidationRun) -> String {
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
    summary
}

fn exit_code_from_findings(findings: &[ValidationFinding]) -> u8 {
    u8::from(findings.iter().any(|finding| finding.severity == "error"))
}

fn taxonomy_summary(taxonomy: &xbrlkit_taxonomy_types::DimensionTaxonomy) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "taxonomy summary:");
    let _ = writeln!(out, "  hypercubes: {}", taxonomy.hypercubes.len());
    for (qname, hypercube) in &taxonomy.hypercubes {
        let _ = writeln!(
            out,
            "    {} ({} dimensions)",
            qname,
            hypercube.dimensions.len()
        );
        for (dim_qname, required) in &hypercube.dimensions {
            let _ = writeln!(
                out,
                "      - {} {}",
                dim_qname,
                if *required { "(required)" } else { "" }
            );
        }
    }

    let _ = writeln!(out, "  dimensions: {}", taxonomy.dimensions.len());
    for qname in taxonomy.dimensions.keys() {
        let _ = writeln!(out, "    {qname}");
    }

    let _ = writeln!(out, "  domains: {}", taxonomy.domains.len());
    for (qname, domain) in &taxonomy.domains {
        let _ = writeln!(out, "    {} ({} members)", qname, domain.members.len());
        for root in &domain.roots {
            let _ = writeln!(out, "      - {root}");
        }
    }

    if !taxonomy.concept_hypercubes.is_empty() {
        let _ = writeln!(
            out,
            "  concept-hypercube associations: {}",
            taxonomy.concept_hypercubes.len()
        );
    }

    out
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
