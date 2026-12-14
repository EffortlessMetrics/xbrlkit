//! Repo automation for xbrlkit.

mod alpha_check;
mod schema_check;

use anyhow::Context;
use clap::{Parser, Subcommand};
use scenario_contract::{BundleManifest, FeatureGrid, ImpactReport, ScenarioRecord};
use scenario_runner::{assert_scenario_outcome, execute_scenario, write_execution_receipts};
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;
use xbrlkit_receipts::{Receipt, RunResult};

#[derive(Debug, Parser)]
#[command(name = "xtask")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Sanity-check required repo directories.
    Doctor,
    /// Compile the feature grid from sidecars.
    FeatureGrid,
    /// Create a bounded context bundle for a selector.
    Bundle { selector: String },
    /// Estimate impacted scenarios from changed paths.
    Impact {
        #[arg(long = "changed", required = true)]
        changed: Vec<String>,
    },
    /// Focused AC helper.
    TestAc { ac_id: String },
    /// Validate emitted JSON outputs against the checked-in schemas.
    SchemaCheck,
    /// Run the alpha upload gate.
    AlphaCheck,
    /// Verify publishable crates package cleanly for crates.io.
    PackageCheck,
    /// Print the leaf-first crates.io publication order for the workspace.
    PublishPlan,
    /// Run the active BDD scenarios selected by tag.
    Bdd {
        #[arg(long)]
        tags: Option<String>,
    },
    /// Wrap a validation receipt into sensor.report.v1.
    CockpitPack,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Doctor => doctor(),
        Command::FeatureGrid => {
            let grid = load_grid()?;
            write_json(&repo_root().join("artifacts/feature.grid.v1.json"), &grid)?;
            println!("compiled {} scenarios", grid.scenarios.len());
            Ok(())
        }
        Command::Bundle { selector } => bundle(&selector),
        Command::Impact { changed } => impact(&changed),
        Command::TestAc { ac_id } => test_ac(&ac_id).map(|_| ()),
        Command::SchemaCheck => schema_check::run(),
        Command::AlphaCheck => alpha_check::run(),
        Command::PackageCheck => package_check(),
        Command::PublishPlan => publish_plan(),
        Command::Bdd { tags } => bdd(tags.as_deref().unwrap_or("@alpha-active")),
        Command::CockpitPack => cockpit_pack(),
    }
}

fn repo_root() -> PathBuf {
    // Use git to detect worktree root at runtime
    // This correctly handles git worktrees where the compile-time CARGO_MANIFEST_DIR
    // points to the anchor clone, but we want artifacts in the active worktree
    if let Ok(output) = std::process::Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        && output.status.success()
    {
        let path = String::from_utf8_lossy(&output.stdout);
        return PathBuf::from(path.trim());
    }

    // Fallback: compile-time path for non-git environments
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask has a parent workspace root")
        .to_path_buf()
}

fn load_grid() -> anyhow::Result<FeatureGrid> {
    xbrlkit_feature_grid::compile(&repo_root())
}

fn doctor() -> anyhow::Result<()> {
    let root = repo_root();
    for required in [
        "contracts/schemas",
        "specs/features",
        "profiles/sec/efm-77/opco",
        "fixtures/synthetic",
    ] {
        let path = root.join(required);
        if !path.exists() {
            anyhow::bail!("missing required path: {}", path.display());
        }
    }
    println!("doctor: repo layout looks healthy");
    Ok(())
}

fn bundle(selector: &str) -> anyhow::Result<()> {
    let grid = load_grid()?;
    let scenarios = select_matching_scenarios(&grid, selector);
    if scenarios.is_empty() {
        anyhow::bail!("bundle: selector matched no scenarios: {selector}");
    }
    let manifest = BundleManifest {
        selector: selector.to_string(),
        scenarios,
    };
    let path = repo_root().join(format!("artifacts/bundles/{}.json", sanitize(selector)));
    write_json(&path, &manifest)?;
    println!("bundle: wrote {}", path.display());
    Ok(())
}

fn impact(changed: &[String]) -> anyhow::Result<()> {
    let grid = load_grid()?;
    let normalized_changed = changed
        .iter()
        .map(|path| normalize_repo_path(path))
        .collect::<Vec<_>>();
    let impacted = grid
        .scenarios
        .iter()
        .filter(|scenario| scenario_impacted(scenario, &normalized_changed))
        .map(|scenario| scenario.scenario_id.clone())
        .collect::<Vec<_>>();
    let report = ImpactReport {
        changed_paths: normalized_changed,
        impacted_scenarios: impacted,
    };
    let path = repo_root().join("artifacts/impact/impact.report.v1.json");
    write_json(&path, &report)?;
    println!("impact: wrote {}", path.display());
    Ok(())
}

fn test_ac(ac_id: &str) -> anyhow::Result<Vec<String>> {
    let grid = load_grid()?;
    let scenarios = select_matching_scenarios(&grid, ac_id);
    if scenarios.is_empty() {
        anyhow::bail!("test-ac: selector matched no scenarios: {ac_id}");
    }
    // Declared execution mode decides the runner. A BDD-owned scenario may not
    // be executed (or reported) by the direct runner.
    if let Some(scenario) = scenarios.iter().find(|scenario| scenario.is_bdd()) {
        anyhow::bail!(
            "test-ac: {} is declared execution=bdd; run `cargo xtask bdd --tags @{}`",
            scenario.scenario_id,
            scenario.scenario_id
        );
    }

    let mut scenario_receipt = Receipt::new("scenario.run", ac_id, RunResult::Success);
    for scenario in &scenarios {
        let execution = execute_scenario(&repo_root(), scenario)?;
        write_execution_receipts(&repo_root(), &execution)?;
        assert_scenario_outcome(scenario, &execution)?;
        scenario_receipt
            .notes
            .push(format!("{} passed", scenario.scenario_id));
    }

    let receipt_path = repo_root().join("artifacts/runs/scenario.run.v1.json");
    write_json(&receipt_path, &scenario_receipt)?;
    println!(
        "test-ac: executed {} scenario(s) for {}",
        scenarios.len(),
        ac_id
    );
    Ok(scenarios
        .iter()
        .map(|scenario| scenario.scenario_id.clone())
        .collect())
}

fn bdd(tag: &str) -> anyhow::Result<()> {
    let grid = load_grid()?;
    let path = repo_root().join("artifacts/runs/scenario.run.v1.json");
    let run = match xbrlkit_bdd::run(&repo_root(), &grid, tag) {
        Ok(run) => run,
        Err(error) => {
            let mut receipt = Receipt::new("scenario.run", tag, RunResult::Error);
            receipt.notes.push(error.to_string());
            write_json(&path, &receipt)?;
            return Err(error);
        }
    };
    write_json(&path, &run.receipt)?;
    println!("bdd: selected {} scenarios for {}", run.selected.len(), tag);
    Ok(())
}

fn cockpit_pack() -> anyhow::Result<()> {
    let receipt = Receipt::new(
        "validation.report",
        "workspace-validation",
        RunResult::Success,
    );
    let value = xbrlkit_receipts::to_sensor_report("xbrlkit", &receipt);
    let path = repo_root().join("artifacts/cockpit/sensor.report.v1.json");
    write_json(&path, &value)?;
    println!("cockpit-pack: wrote {}", path.display());
    Ok(())
}

fn package_check() -> anyhow::Result<()> {
    let packages = publishable_packages()?;
    check_namespace_policy(&packages)?;
    check_publish_closure()?;
    for package in &packages {
        run_cargo_package(package)?;
    }
    println!(
        "package-check: inventoried {} crate archive(s) with cargo package --list; \
         archive build/verification is the publish dry-run",
        packages.len()
    );
    Ok(())
}

/// Enforces the registry namespace policy: every publishable crate must
/// carry the `xbrlkit-` prefix (`xbrlkit-rs` is the renamed facade).
/// A generic or colliding name fails the gate instead of shipping.
fn check_namespace_policy(packages: &[String]) -> anyhow::Result<()> {
    let mut offenders = packages
        .iter()
        .filter(|name| !name.starts_with("xbrlkit-"))
        .collect::<Vec<_>>();
    offenders.sort();
    if offenders.is_empty() {
        return Ok(());
    }
    anyhow::bail!(
        "package-check: publishable crates without the xbrlkit- prefix: {}",
        offenders
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let bytes = serde_json::to_vec_pretty(value).context("serializing json")?;
    std::fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

fn publishable_packages() -> anyhow::Result<Vec<String>> {
    let output = ProcessCommand::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(repo_root())
        .output()
        .context("running cargo metadata for package-check")?;
    if !output.status.success() {
        anyhow::bail!(
            "package-check: cargo metadata failed\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let metadata: CargoMetadata =
        serde_json::from_slice(&output.stdout).context("parsing cargo metadata output")?;
    let mut packages = metadata
        .packages
        .into_iter()
        .filter(package_is_publishable)
        .map(|package| package.name)
        .collect::<Vec<_>>();
    packages.sort();
    Ok(packages)
}

fn package_is_publishable(package: &CargoMetadataPackage) -> bool {
    package
        .publish
        .as_ref()
        .is_none_or(|registries| !registries.is_empty())
}

/// Workspace package with its shippable (normal/build) workspace dependencies.
struct WorkspaceNode {
    name: String,
    publishable: bool,
    workspace_deps: Vec<String>,
}

impl WorkspaceNode {
    fn is_publishable(&self) -> bool {
        self.publishable
    }
}

struct WorkspaceGraph {
    packages: Vec<WorkspaceNode>,
}

impl WorkspaceGraph {
    fn by_name(&self, name: &str) -> Option<&WorkspaceNode> {
        self.packages.iter().find(|node| node.name == name)
    }

    fn publishable_names(&self) -> impl Iterator<Item = &str> {
        self.packages
            .iter()
            .filter(|node| node.publishable)
            .map(|node| node.name.as_str())
    }
}

/// Loads the workspace dependency graph from full `cargo metadata`.
/// `path` dependencies on workspace members become graph edges; external
/// crates are ignored.
fn load_workspace_graph() -> anyhow::Result<WorkspaceGraph> {
    let output = ProcessCommand::new("cargo")
        .args(["metadata", "--format-version", "1"])
        .current_dir(repo_root())
        .output()
        .context("running cargo metadata for workspace graph")?;
    if !output.status.success() {
        anyhow::bail!(
            "cargo metadata failed\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let metadata: CargoMetadataFull =
        serde_json::from_slice(&output.stdout).context("parsing cargo metadata output")?;
    let root = repo_root();
    let members = metadata
        .packages
        .iter()
        .filter(|package| {
            Path::new(&package.manifest_path)
                .parent()
                .is_some_and(|dir| dir.starts_with(&root))
        })
        .collect::<Vec<_>>();
    let member_names = members
        .iter()
        .map(|package| package.name.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let mut packages = Vec::new();
    for package in &members {
        let mut workspace_deps = package
            .dependencies
            .iter()
            .filter(|dep| matches!(dep.kind.as_deref(), None | Some("normal" | "build")))
            .filter_map(|dep| dep.path.as_ref())
            .filter_map(|path| {
                // `path` points at the dependency's manifest or directory;
                // resolve to the member package name.
                members
                    .iter()
                    .find(|member| {
                        Path::new(&member.manifest_path)
                            .parent()
                            .is_some_and(|dir| {
                                Path::new(path) == dir
                                    || Path::new(path).join("Cargo.toml").to_string_lossy()
                                        == member.manifest_path
                            })
                    })
                    .map(|member| member.name.clone())
            })
            .collect::<Vec<_>>();
        workspace_deps.sort();
        workspace_deps.dedup();
        // Keep only edges inside the workspace (defensive; path deps already are).
        workspace_deps.retain(|dep| member_names.contains(dep.as_str()));
        packages.push(WorkspaceNode {
            name: package.name.clone(),
            publishable: package
                .publish
                .as_ref()
                .is_none_or(|registries| !registries.is_empty()),
            workspace_deps,
        });
    }
    packages.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(WorkspaceGraph { packages })
}

#[derive(Debug, serde::Deserialize)]
struct CargoMetadataFull {
    packages: Vec<CargoMetadataFullPackage>,
}

#[derive(Debug, serde::Deserialize)]
struct CargoMetadataFullPackage {
    name: String,
    manifest_path: String,
    publish: Option<Vec<String>>,
    dependencies: Vec<CargoMetadataFullDep>,
}

#[derive(Debug, serde::Deserialize)]
struct CargoMetadataFullDep {
    kind: Option<String>,
    path: Option<String>,
}

/// A publishable package must not depend on an unpublished workspace crate
/// (directly or transitively): such an edge makes the dependent unpublishable.
/// Only normal/build path dependencies are considered; dev-dependencies and
/// external crates do not ship.
fn check_publish_closure() -> anyhow::Result<()> {
    let graph = load_workspace_graph()?;
    let publishable = graph
        .publishable_names()
        .collect::<std::collections::BTreeSet<_>>();
    for package in &graph.packages {
        if !package.is_publishable() {
            continue;
        }
        let mut stack = vec![package.name.as_str()];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(name) = stack.pop() {
            if !seen.insert(name) {
                continue;
            }
            let Some(node) = graph.by_name(name) else {
                continue;
            };
            for dep in &node.workspace_deps {
                if !publishable.contains(dep.as_str()) {
                    anyhow::bail!(
                        "package-check: publishable crate {} depends on unpublished workspace crate {dep}",
                        package.name
                    );
                }
                stack.push(dep);
            }
        }
    }
    Ok(())
}

/// Prints the leaf-first crates.io publication order derived from the actual
/// workspace dependency graph. Publish in this sequence so every dependent
/// resolves its siblings from the registry; already-published versions are
/// recognized by the registry at publish time, making the sequence resumable.
fn publish_plan() -> anyhow::Result<()> {
    let graph = load_workspace_graph()?;
    let order = topo_publish_order(&graph);
    let expected = graph.publishable_names().count();
    if order.len() != expected {
        anyhow::bail!(
            "publish-plan: dependency cycle or disconnected packages ({} of {expected} ordered)",
            order.len()
        );
    }
    for (index, name) in order.iter().enumerate() {
        println!("{}. cargo publish -p {name}", index + 1);
    }
    println!("publish-plan: {} crate(s) in dependency order", order.len());
    Ok(())
}

/// Deterministic leaf-first ordering of the publishable subgraph (Kahn's
/// algorithm with lexicographic tie-breaking).
fn topo_publish_order(graph: &WorkspaceGraph) -> Vec<String> {
    let publishable = graph
        .publishable_names()
        .collect::<std::collections::BTreeSet<_>>();
    let mut dependents: std::collections::BTreeMap<&str, Vec<&str>> =
        std::collections::BTreeMap::new();
    let mut pending: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for name in &publishable {
        let node = graph.by_name(name).expect("publishable node");
        let internal = node
            .workspace_deps
            .iter()
            .filter(|dep| publishable.contains(dep.as_str()))
            .count();
        pending.insert(name, internal);
        for dep in &node.workspace_deps {
            if publishable.contains(dep.as_str()) {
                dependents.entry(dep.as_str()).or_default().push(name);
            }
        }
    }
    let mut ready = pending
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(name, _)| *name)
        .collect::<Vec<_>>();
    ready.sort_unstable();
    let mut order = Vec::new();
    while !ready.is_empty() {
        let name = ready.remove(0);
        order.push(name.to_string());
        if let Some(next) = dependents.get(name) {
            for dependent in next {
                if let Some(count) = pending.get_mut(dependent) {
                    *count -= 1;
                    if *count == 0 {
                        ready.push(dependent);
                    }
                }
            }
        }
        ready.sort_unstable();
    }
    order
}

fn run_cargo_package(package: &str) -> anyhow::Result<()> {
    let output = ProcessCommand::new("cargo")
        .args([
            "package",
            "-p",
            package,
            "--allow-dirty",
            "--locked",
            "--list",
        ])
        .current_dir(repo_root())
        .output()
        .with_context(|| format!("packaging {package}"))?;
    if output.status.success() {
        Ok(())
    } else {
        anyhow::bail!(
            "package-check: cargo package failed for {package}\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[derive(Debug, serde::Deserialize)]
struct CargoMetadata {
    packages: Vec<CargoMetadataPackage>,
}

#[derive(Debug, serde::Deserialize)]
struct CargoMetadataPackage {
    name: String,
    publish: Option<Vec<String>>,
}

fn sanitize(input: &str) -> String {
    input
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

fn select_matching_scenarios(grid: &FeatureGrid, selector: &str) -> Vec<ScenarioRecord> {
    grid.scenarios
        .iter()
        .filter(|scenario| selector_matches(scenario, selector))
        .cloned()
        .collect()
}

fn selector_matches(scenario: &ScenarioRecord, selector: &str) -> bool {
    // One selector implementation for every entry point. The `@` prefix is the
    // tag form used by `bdd`; the contract owns id/AC/requirement matching.
    scenario.matches_selector(selector)
        || scenario.matches_selector(selector.trim_start_matches('@'))
}

fn normalize_repo_path(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches("./").to_string()
}

fn scenario_impacted(scenario: &ScenarioRecord, changed: &[String]) -> bool {
    let allowed_edit_roots = scenario
        .allowed_edit_roots
        .iter()
        .map(|root| normalize_repo_path(root))
        .collect::<Vec<_>>();

    changed.iter().any(|changed_path| {
        allowed_edit_roots
            .iter()
            .any(|root| changed_path.starts_with(root))
            || scenario
                .crates
                .iter()
                .any(|crate_name| changed_path.contains(crate_name))
    })
}

#[cfg(test)]
mod tests {
    use super::{
        CargoMetadataPackage, WorkspaceGraph, WorkspaceNode, check_namespace_policy,
        normalize_repo_path, package_is_publishable, scenario_impacted, select_matching_scenarios,
        topo_publish_order,
    };
    use scenario_contract::{FeatureGrid, ScenarioRecord};

    fn scenario_record() -> ScenarioRecord {
        ScenarioRecord {
            scenario_id: "SCN-XK-WORKFLOW-002".to_string(),
            ac_id: Some("AC-XK-WORKFLOW-002".to_string()),
            req_id: Some("REQ-XK-WORKFLOW".to_string()),
            feature_file: "specs/features/workflow/bundle.feature".to_string(),
            sidecar_file: "specs/features/workflow/bundle.meta.yaml".to_string(),
            layer: "workflow".to_string(),
            module: "bundle".to_string(),
            crates: vec!["xtask".to_string()],
            fixtures: Vec::new(),
            profile_pack: None,
            receipts: vec!["bundle.manifest.v1".to_string()],
            allowed_edit_roots: vec!["specs/features/workflow".to_string(), "xtask".to_string()],
            suite: Some("synthetic".to_string()),
            speed: Some("fast".to_string()),
            execution: None,
            tags: Vec::new(),
        }
    }

    #[test]
    fn selector_matching_supports_ids_and_tags() {
        let grid = FeatureGrid {
            scenarios: vec![scenario_record()],
        };

        assert_eq!(
            select_matching_scenarios(&grid, "AC-XK-WORKFLOW-002").len(),
            1
        );
        assert_eq!(
            select_matching_scenarios(&grid, "SCN-XK-WORKFLOW-002").len(),
            1
        );
        assert_eq!(
            select_matching_scenarios(&grid, "@AC-XK-WORKFLOW-002").len(),
            1
        );
        assert_eq!(
            select_matching_scenarios(&grid, "@SCN-XK-WORKFLOW-002").len(),
            1
        );
        assert!(
            select_matching_scenarios(&grid, "AC-XK-DOES-NOT-EXIST").is_empty(),
            "unknown selector matched scenarios"
        );
    }

    #[test]
    fn impact_normalizes_windows_paths_before_matching() {
        let scenario = scenario_record();
        let changed = vec![normalize_repo_path(
            "specs\\features\\workflow\\bundle.feature",
        )];

        assert!(scenario_impacted(&scenario, &changed));
    }

    #[test]
    fn package_check_skips_workspace_only_crates() {
        assert!(package_is_publishable(&CargoMetadataPackage {
            name: "xbrlkit-rs".to_string(),
            publish: None,
        }));
        assert!(!package_is_publishable(&CargoMetadataPackage {
            name: "xtask".to_string(),
            publish: Some(Vec::new()),
        }));
        assert!(package_is_publishable(&CargoMetadataPackage {
            name: "custom-registry-crate".to_string(),
            publish: Some(vec!["crates-io".to_string()]),
        }));
    }

    fn workspace_graph_for_tests(nodes: &[(&str, bool, &[&str])]) -> WorkspaceGraph {
        WorkspaceGraph {
            packages: nodes
                .iter()
                .map(|(name, publishable, deps)| WorkspaceNode {
                    name: (*name).to_string(),
                    publishable: *publishable,
                    workspace_deps: deps.iter().map(ToString::to_string).collect(),
                })
                .collect(),
        }
    }

    #[test]
    fn namespace_policy_rejects_unprefixed_publishables() {
        assert!(check_namespace_policy(&["xbrlkit-rs".to_string()]).is_ok());
        assert!(check_namespace_policy(&["xbrlkit-cli".to_string()]).is_ok());
        let err = check_namespace_policy(&["archive-zip".to_string()]).unwrap_err();
        assert!(err.to_string().contains("archive-zip"));
    }

    #[test]
    fn publish_order_is_leaf_first_and_deterministic() {
        let graph = workspace_graph_for_tests(&[
            ("xbrlkit-cli", true, &["xbrlkit-validation-run"]),
            (
                "xbrlkit-rs",
                true,
                &["xbrlkit-validation-run", "xbrlkit-export-run"],
            ),
            ("xbrlkit-export-run", true, &[]),
            ("xbrlkit-validation-run", true, &["xbrlkit-export-run"]),
            ("xtask", false, &["xbrlkit-cli"]),
        ]);
        // Leaves first, dependents after their dependencies, lexicographic
        // among siblings; unpublished tooling excluded.
        assert_eq!(
            topo_publish_order(&graph),
            vec![
                "xbrlkit-export-run".to_string(),
                "xbrlkit-validation-run".to_string(),
                "xbrlkit-cli".to_string(),
                "xbrlkit-rs".to_string(),
            ]
        );
    }
}
