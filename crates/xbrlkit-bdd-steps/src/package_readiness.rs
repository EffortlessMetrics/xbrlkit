//! Authoritative Cargo-metadata validation for the package-readiness inventory.

use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

/// Publishable crates expected in the workspace.
pub const EXPECTED_PUBLIC_PACKAGES: [&str; 11] = [
    "xbrlkit-contexts",
    "xbrlkit-receipts",
    "xbrlkit-report-types",
    "xbrlkit-stream",
    "xbrlkit-taxonomy-types",
    "xbrlkit-inline",
    "xbrlkit-profiles",
    "xbrlkit-taxonomy-loader",
    "xbrlkit-validation",
    "xbrlkit-rs",
    "xbrlkit-cli",
];

/// Private workspace crates expected to be excluded from publication.
pub const EXPECTED_PRIVATE_PACKAGES: [&str; 6] = [
    "xbrlkit-scenario-contract",
    "xbrlkit-feature-grid",
    "xbrlkit-scenario-runner",
    "xbrlkit-bdd-steps",
    "xbrlkit-bdd",
    "xtask",
];

const EXPECTED_VERSION: &str = env!("CARGO_PKG_VERSION");
const EXPECTED_LICENSE: &str = "AGPL-3.0-or-later";
const EXPECTED_REPOSITORY: &str = "https://github.com/EffortlessMetrics/xbrlkit";
const EXPECTED_RUST_VERSION: &str = "1.100.1";
const EXPECTED_CLI_PACKAGE: &str = "xbrlkit-cli";

/// Dependency kind reported by a Cargo resolve edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DependencyKind {
    Normal,
    Build,
    Dev,
}

/// One declared kind (and optional target predicate) of a resolve edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveDependencyKind {
    pub kind: DependencyKind,
    pub target: Option<String>,
}

/// A dependency edge in the resolved workspace graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveDep {
    pub pkg: String,
    pub dep_kinds: Vec<ResolveDependencyKind>,
}

/// A node in the resolved workspace graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveNode {
    pub id: String,
    pub deps: Vec<ResolveDep>,
}

/// Publication-relevant package metadata resolved from Cargo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageMetadata {
    pub id: String,
    pub name: String,
    pub version: String,
    pub license: Option<String>,
    pub repository: Option<String>,
    pub rust_version: Option<String>,
    /// `None` means unrestricted publication; `Some([])` means private.
    pub publish: Option<Vec<String>>,
}

/// Workspace metadata extracted from `cargo metadata` JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metadata {
    pub workspace_packages: Vec<PackageMetadata>,
    pub resolve_nodes: Vec<ResolveNode>,
}

impl Metadata {
    /// Extracts the workspace packages and resolved graph from Cargo metadata JSON.
    pub fn from_json(value: &Value) -> Result<Self> {
        let members = value
            .get("workspace_members")
            .and_then(Value::as_array)
            .context("cargo metadata is missing workspace_members")?
            .iter()
            .map(|member| {
                member
                    .as_str()
                    .map(str::to_string)
                    .context("cargo metadata workspace_members entries must be strings")
            })
            .collect::<Result<BTreeSet<_>>>()?;
        let workspace_packages = parse_workspace_packages(value, &members)?;
        let resolve_nodes = parse_resolve_nodes(value)?;
        Ok(Self {
            workspace_packages,
            resolve_nodes,
        })
    }
}

fn parse_workspace_packages(
    value: &Value,
    members: &BTreeSet<String>,
) -> Result<Vec<PackageMetadata>> {
    let packages = value
        .get("packages")
        .and_then(Value::as_array)
        .context("cargo metadata is missing packages")?;
    let mut workspace_packages = Vec::new();
    for package in packages {
        let id = required_str(package, "id")?;
        if !members.contains(id) {
            continue;
        }
        let name = required_str(package, "name")?.to_string();
        let version = required_str(package, "version")?.to_string();
        let publish = match package.get("publish") {
            None | Some(Value::Null) => None,
            Some(Value::Array(registries)) => Some(
                registries
                    .iter()
                    .map(|registry| {
                        registry.as_str().map(str::to_string).with_context(|| {
                            format!("package {name} has a non-string publish registry")
                        })
                    })
                    .collect::<Result<Vec<_>>>()?,
            ),
            Some(_) => bail!("package {name} has invalid publish metadata"),
        };
        workspace_packages.push(PackageMetadata {
            id: id.to_string(),
            name,
            version,
            license: optional_str(package, "license")?,
            repository: optional_str(package, "repository")?,
            rust_version: optional_str(package, "rust_version")?,
            publish,
        });
    }
    workspace_packages.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(workspace_packages)
}

fn parse_resolve_nodes(value: &Value) -> Result<Vec<ResolveNode>> {
    let resolve = value
        .get("resolve")
        .context("cargo metadata is missing resolve section")?;
    let nodes = resolve
        .get("nodes")
        .and_then(Value::as_array)
        .context("cargo metadata resolve section is missing nodes")?;
    let mut resolve_nodes = Vec::with_capacity(nodes.len());
    for node in nodes {
        let id = required_str(node, "id")?.to_string();
        let deps = node
            .get("deps")
            .and_then(Value::as_array)
            .context("cargo metadata resolve node is missing deps")?;
        let mut parsed_deps = Vec::with_capacity(deps.len());
        for dep in deps {
            parsed_deps.push(parse_resolve_dep(dep)?);
        }
        resolve_nodes.push(ResolveNode {
            id,
            deps: parsed_deps,
        });
    }
    Ok(resolve_nodes)
}

fn parse_resolve_dep(dep: &Value) -> Result<ResolveDep> {
    let pkg = required_str(dep, "pkg")?.to_string();
    let dep_kinds = dep
        .get("dep_kinds")
        .and_then(Value::as_array)
        .context("cargo metadata resolve dependency is missing dep_kinds")?;
    let mut parsed_kinds = Vec::with_capacity(dep_kinds.len());
    for dep_kind in dep_kinds {
        let kind = match dep_kind.get("kind") {
            None | Some(Value::Null) => DependencyKind::Normal,
            Some(Value::String(kind)) => match kind.as_str() {
                "normal" => DependencyKind::Normal,
                "build" => DependencyKind::Build,
                "dev" => DependencyKind::Dev,
                other => bail!("unsupported dependency kind {other:?}"),
            },
            Some(_) => bail!("dependency kind must be a string or null"),
        };
        parsed_kinds.push(ResolveDependencyKind {
            kind,
            target: optional_str(dep_kind, "target")?,
        });
    }
    Ok(ResolveDep {
        pkg,
        dep_kinds: parsed_kinds,
    })
}

fn required_str<'a>(object: &'a Value, field: &str) -> Result<&'a str> {
    object
        .get(field)
        .and_then(Value::as_str)
        .with_context(|| format!("cargo metadata field {field:?} must be a string"))
}

fn optional_str(object: &Value, field: &str) -> Result<Option<String>> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => bail!("cargo metadata field {field:?} must be a string or null"),
    }
}

/// One publishable package and the resolved metadata asserted for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishablePackage {
    pub name: String,
    pub version: String,
    pub license: Option<String>,
    pub repository: Option<String>,
    pub rust_version: Option<String>,
    /// `Some` when publication is restricted to the listed registries.
    pub publish_registries: Option<Vec<String>>,
}

/// Validated publication inventory derived from Cargo metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inventory {
    pub publishable: Vec<PublishablePackage>,
    pub private: Vec<String>,
    /// Dev-dependency edges from publishable crates to private workspace crates.
    /// These do not ship and are reported rather than treated as fatal.
    pub dev_private_edges: Vec<String>,
}

impl Inventory {
    /// Publishable package names in deterministic order.
    #[must_use]
    pub fn publishable_names(&self) -> Vec<String> {
        self.publishable
            .iter()
            .map(|package| package.name.clone())
            .collect()
    }

    /// Private package names in deterministic order.
    #[must_use]
    pub fn private_names(&self) -> Vec<String> {
        self.private.clone()
    }

    /// Re-assert namespace and release-metadata inheritance from stored data.
    pub fn assert_namespaced_and_inherited(&self) -> Result<()> {
        let violations = namespace_and_metadata_violations(self);
        if violations.is_empty() {
            Ok(())
        } else {
            bail!(
                "publication inventory validation failed:\n- {}",
                violations.join("\n- ")
            )
        }
    }

    /// Run the binary from this checkout. A binary on PATH may be another release.
    pub fn assert_cli_version(&self, repo_root: &Path) -> Result<()> {
        let cli = self
            .publishable
            .iter()
            .find(|p| p.name == EXPECTED_CLI_PACKAGE)
            .context("no publishable CLI")?;
        let output = Command::new("cargo")
            .args([
                "run",
                "--quiet",
                "--offline",
                "--locked",
                "-p",
                &cli.name,
                "--",
                "--version",
            ])
            .current_dir(repo_root)
            .output()
            .context("running the workspace CLI with --version")?;
        let actual = String::from_utf8(output.stdout)?;
        let expected = format!("{} {}", cli.name, cli.version);
        if !output.status.success() || actual.trim_end() != expected {
            bail!(
                "expected {expected:?}, got {actual:?} with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
        }
        Ok(())
    }

    /// Re-assert that no private package appears in the publication inventory.
    pub fn assert_private_excluded(&self) -> Result<()> {
        if self.private.is_empty() {
            bail!("no private packages were discovered");
        }
        for name in &self.private {
            if self.publishable.iter().any(|package| package.name == *name) {
                bail!("private package {name} leaked into the publishable inventory");
            }
        }
        Ok(())
    }
}

fn namespace_and_metadata_violations(inventory: &Inventory) -> Vec<String> {
    let mut violations = Vec::new();
    for package in &inventory.publishable {
        if !package.name.starts_with("xbrlkit-") {
            violations.push(format!(
                "publishable package {} is not in the xbrlkit- namespace",
                package.name
            ));
        }
        if package.version != EXPECTED_VERSION {
            violations.push(format!(
                "publishable package {} has version {:?}, expected {EXPECTED_VERSION:?}",
                package.name, package.version
            ));
        }
        if package.license.as_deref() != Some(EXPECTED_LICENSE) {
            violations.push(format!(
                "publishable package {} has license {:?}, expected {EXPECTED_LICENSE:?}",
                package.name, package.license
            ));
        }
        if package.repository.as_deref() != Some(EXPECTED_REPOSITORY) {
            violations.push(format!(
                "publishable package {} has repository {:?}, expected {EXPECTED_REPOSITORY:?}",
                package.name, package.repository
            ));
        }
        if package.rust_version.as_deref() != Some(EXPECTED_RUST_VERSION) {
            violations.push(format!(
                "publishable package {} has rust_version {:?}, expected {EXPECTED_RUST_VERSION:?}",
                package.name, package.rust_version
            ));
        }
    }
    if !inventory
        .publishable
        .iter()
        .any(|package| package.name == EXPECTED_CLI_PACKAGE)
    {
        violations.push(format!(
            "expected CLI package {EXPECTED_CLI_PACKAGE} to be publishable"
        ));
    }
    violations
}

/// Loads the workspace inventory from authoritative Cargo metadata.
///
/// Only offline, locked metadata inspection is used so acceptance never
/// touches the network.
pub fn load_workspace_inventory(repo_root: &Path) -> Result<Inventory> {
    let metadata = load_metadata(repo_root)?;
    validate_metadata(&metadata)
}

fn load_metadata(repo_root: &Path) -> Result<Metadata> {
    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--offline", "--locked"])
        .current_dir(repo_root)
        .output()
        .with_context(|| {
            format!(
                "failed to run `cargo metadata --format-version 1 --offline --locked` in {}",
                repo_root.display()
            )
        })?;
    if !output.status.success() {
        bail!(
            "`cargo metadata --format-version 1 --offline --locked` failed in {} with {}\nstderr:\n{}",
            repo_root.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let value: Value = serde_json::from_slice(&output.stdout).with_context(|| {
        format!(
            "parsing `cargo metadata` JSON output from {}",
            repo_root.display()
        )
    })?;
    check_public_requirements(&value)?;
    Metadata::from_json(&value)
}

/// Local paths can conceal a broader requirement after publication. Inspect the
/// actual package name (including renamed dependencies) and the registry range.
fn check_public_requirements(metadata: &Value) -> Result<()> {
    let expected = format!("={EXPECTED_VERSION}");
    for package in metadata["packages"]
        .as_array()
        .context("missing packages")?
    {
        let name = required_str(package, "name")?;
        if !EXPECTED_PUBLIC_PACKAGES.contains(&name) {
            continue;
        }
        for dep in package["dependencies"]
            .as_array()
            .context("missing dependencies")?
        {
            let sibling = required_str(dep, "name")?;
            if EXPECTED_PUBLIC_PACKAGES.contains(&sibling) {
                let req = required_str(dep, "req")?;
                if req != expected {
                    bail!("{name} requires {sibling} {req}, expected {expected}");
                }
            }
        }
    }
    Ok(())
}

/// Validates a Cargo metadata snapshot against the expected publication inventory.
pub fn validate_metadata(metadata: &Metadata) -> Result<Inventory> {
    let mut publishable = BTreeMap::new();
    let mut private = BTreeMap::new();
    for package in &metadata.workspace_packages {
        if matches!(&package.publish, Some(registries) if registries.is_empty()) {
            private.insert(package.name.as_str(), package);
        } else {
            publishable.insert(package.name.as_str(), package);
        }
    }

    let mut errors = set_violations(&publishable, &private);
    let mut inventory = Inventory {
        publishable: publishable
            .values()
            .map(|package| PublishablePackage {
                name: package.name.clone(),
                version: package.version.clone(),
                license: package.license.clone(),
                repository: package.repository.clone(),
                rust_version: package.rust_version.clone(),
                publish_registries: package.publish.clone(),
            })
            .collect(),
        private: private.keys().map(|name| (*name).to_string()).collect(),
        dev_private_edges: Vec::new(),
    };
    errors.extend(namespace_and_metadata_violations(&inventory));

    let (closure_errors, dev_edges) =
        dependency_closure_violations(metadata, &publishable, &private);
    errors.extend(closure_errors);

    if errors.is_empty() {
        inventory.dev_private_edges = dev_edges;
        Ok(inventory)
    } else {
        bail!(
            "package readiness validation failed:\n- {}",
            errors.join("\n- ")
        )
    }
}

fn set_violations(
    publishable: &BTreeMap<&str, &PackageMetadata>,
    private: &BTreeMap<&str, &PackageMetadata>,
) -> Vec<String> {
    let mut errors = Vec::new();
    for expected in EXPECTED_PUBLIC_PACKAGES {
        if !publishable.contains_key(expected) {
            errors.push(format!("missing expected publishable package {expected}"));
        }
    }
    for actual in publishable.keys() {
        if !EXPECTED_PUBLIC_PACKAGES.contains(actual) {
            errors.push(format!("unexpected publishable package {actual}"));
        }
    }
    for expected in EXPECTED_PRIVATE_PACKAGES {
        if !private.contains_key(expected) {
            errors.push(format!("missing expected private package {expected}"));
        }
    }
    for actual in private.keys() {
        if !EXPECTED_PRIVATE_PACKAGES.contains(actual) {
            errors.push(format!("unexpected private package {actual}"));
        }
    }
    errors
}

fn dependency_closure_violations(
    metadata: &Metadata,
    publishable: &BTreeMap<&str, &PackageMetadata>,
    private: &BTreeMap<&str, &PackageMetadata>,
) -> (Vec<String>, Vec<String>) {
    let mut errors = Vec::new();
    let packages_by_id: BTreeMap<&str, &PackageMetadata> = metadata
        .workspace_packages
        .iter()
        .map(|package| (package.id.as_str(), package))
        .collect();
    let node_ids: BTreeSet<&str> = metadata
        .resolve_nodes
        .iter()
        .map(|node| node.id.as_str())
        .collect();
    for name in publishable.keys() {
        let id = metadata
            .workspace_packages
            .iter()
            .find(|package| package.name == *name)
            .map_or("", |package| package.id.as_str());
        if !node_ids.contains(id) {
            errors.push(format!(
                "cargo metadata resolve graph is missing workspace package {name}"
            ));
        }
    }

    let mut dev_private_edges = BTreeSet::new();
    for node in &metadata.resolve_nodes {
        let Some(source) = packages_by_id.get(node.id.as_str()) else {
            continue;
        };
        if !publishable.contains_key(source.name.as_str()) {
            continue;
        }
        for dep in &node.deps {
            let Some(target) = packages_by_id.get(dep.pkg.as_str()) else {
                continue;
            };
            if !private.contains_key(target.name.as_str()) {
                continue;
            }
            for error in edge_violations(source, target, dep) {
                errors.push(error);
            }
            if dep
                .dep_kinds
                .iter()
                .any(|dep_kind| dep_kind.kind == DependencyKind::Dev)
            {
                dev_private_edges.insert(format!("{} --dev--> {}", source.name, target.name));
            }
        }
    }
    (errors, dev_private_edges.into_iter().collect())
}

fn edge_violations(
    source: &PackageMetadata,
    target: &PackageMetadata,
    dep: &ResolveDep,
) -> Vec<String> {
    let shipped_kinds: BTreeSet<DependencyKind> = dep
        .dep_kinds
        .iter()
        .filter(|dep_kind| dep_kind.kind != DependencyKind::Dev)
        .map(|dep_kind| dep_kind.kind)
        .collect();
    shipped_kinds
        .into_iter()
        .map(|kind| {
            let kind_name = match kind {
                DependencyKind::Normal => "normal",
                DependencyKind::Build => "build",
                DependencyKind::Dev => "dev",
            };
            format!(
                "publishable package {} has a {kind_name} dependency on private workspace package {}",
                source.name, target.name
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_sibling_pins_use_real_package_names() -> Result<()> {
        let mut metadata = serde_json::json!({"packages": [{
            "name": "xbrlkit-rs",
            "dependencies": [
                {"name": "xbrlkit-taxonomy-loader", "rename": "taxonomy-loader", "req": format!("={EXPECTED_VERSION}")},
                {"name": "serde", "req": "^1"}
            ]
        }]});
        check_public_requirements(&metadata)?;
        for req in [format!("^{EXPECTED_VERSION}"), "=0.1.0-alpha.4".to_string()] {
            metadata["packages"][0]["dependencies"][0]["req"] = req.into();
            let error = check_public_requirements(&metadata).expect_err("incompatible sibling");
            assert!(error.to_string().contains("xbrlkit-taxonomy-loader"));
        }
        Ok(())
    }

    fn package_id(name: &str) -> String {
        format!("path+file:///repo/{name}#{EXPECTED_VERSION}")
    }

    fn publishable_package(name: &str) -> PackageMetadata {
        PackageMetadata {
            id: package_id(name),
            name: name.to_string(),
            version: EXPECTED_VERSION.to_string(),
            license: Some(EXPECTED_LICENSE.to_string()),
            repository: Some(EXPECTED_REPOSITORY.to_string()),
            rust_version: Some(EXPECTED_RUST_VERSION.to_string()),
            publish: None,
        }
    }

    fn private_package(name: &str) -> PackageMetadata {
        PackageMetadata {
            id: package_id(name),
            name: name.to_string(),
            version: EXPECTED_VERSION.to_string(),
            license: Some(EXPECTED_LICENSE.to_string()),
            repository: Some(EXPECTED_REPOSITORY.to_string()),
            rust_version: Some(EXPECTED_RUST_VERSION.to_string()),
            publish: Some(Vec::new()),
        }
    }

    fn synthetic_metadata() -> Metadata {
        let mut workspace_packages = Vec::new();
        for name in EXPECTED_PUBLIC_PACKAGES {
            workspace_packages.push(publishable_package(name));
        }
        for name in EXPECTED_PRIVATE_PACKAGES {
            workspace_packages.push(private_package(name));
        }
        workspace_packages.sort_by(|a, b| a.name.cmp(&b.name));
        let resolve_nodes = workspace_packages
            .iter()
            .map(|package| ResolveNode {
                id: package.id.clone(),
                deps: Vec::new(),
            })
            .collect();
        Metadata {
            workspace_packages,
            resolve_nodes,
        }
    }

    fn dependency_edge(
        source_id: &str,
        target_name: &str,
        kind: DependencyKind,
        target: Option<&str>,
    ) -> ResolveNode {
        ResolveNode {
            id: source_id.to_string(),
            deps: vec![ResolveDep {
                pkg: package_id(target_name),
                dep_kinds: vec![ResolveDependencyKind {
                    kind,
                    target: target.map(str::to_string),
                }],
            }],
        }
    }

    fn validation_error(metadata: &Metadata) -> String {
        validate_metadata(metadata)
            .expect_err("metadata must fail validation")
            .to_string()
    }

    #[test]
    fn checks_the_actual_locked_workspace_inventory() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let inventory = load_workspace_inventory(&root)?;
        assert_eq!(inventory.publishable.len(), 11);
        assert_eq!(inventory.private.len(), 6);
        inventory.assert_private_excluded()
    }

    #[test]
    fn accepts_expected_inventory() {
        let inventory = validate_metadata(&synthetic_metadata()).expect("inventory is valid");
        assert_eq!(inventory.publishable.len(), 11);
        assert_eq!(inventory.private.len(), 6);
        assert_eq!(inventory.publishable_names().len(), 11);
        assert!(inventory.private_names().contains(&"xtask".to_string()));
        inventory
            .assert_namespaced_and_inherited()
            .expect("metadata assertions must pass");
        inventory
            .assert_private_excluded()
            .expect("private exclusion must pass");
    }

    #[test]
    fn rejects_missing_expected_public_package() {
        let mut metadata = synthetic_metadata();
        metadata
            .workspace_packages
            .retain(|package| package.name != "xbrlkit-stream");
        let error = validation_error(&metadata);
        assert!(
            error.contains("missing expected publishable package xbrlkit-stream"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn rejects_private_package_marked_publishable() {
        let mut metadata = synthetic_metadata();
        let xtask = metadata
            .workspace_packages
            .iter_mut()
            .find(|package| package.name == "xtask")
            .expect("xtask fixture");
        xtask.publish = None;
        let error = validation_error(&metadata);
        assert!(
            error.contains("unexpected publishable package xtask"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn rejects_normal_dependency_on_private_workspace_package() {
        let mut metadata = synthetic_metadata();
        metadata.resolve_nodes.push(dependency_edge(
            &package_id("xbrlkit-stream"),
            "xtask",
            DependencyKind::Normal,
            None,
        ));
        let error = validation_error(&metadata);
        assert!(
            error.contains(
                "publishable package xbrlkit-stream has a normal dependency on private workspace package xtask"
            ),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn rejects_target_specific_build_dependency_on_private_workspace_package() {
        let mut metadata = synthetic_metadata();
        metadata.resolve_nodes.push(dependency_edge(
            &package_id("xbrlkit-stream"),
            "xtask",
            DependencyKind::Build,
            Some("cfg(windows)"),
        ));
        let error = validation_error(&metadata);
        assert!(
            error.contains(
                "publishable package xbrlkit-stream has a build dependency on private workspace package xtask"
            ),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn reports_dev_dependency_on_private_workspace_package() {
        let mut metadata = synthetic_metadata();
        metadata.resolve_nodes.push(dependency_edge(
            &package_id("xbrlkit-stream"),
            "xtask",
            DependencyKind::Dev,
            None,
        ));
        let inventory = validate_metadata(&metadata).expect("dev edges do not ship");
        assert_eq!(
            inventory.dev_private_edges,
            vec!["xbrlkit-stream --dev--> xtask".to_string()]
        );
    }

    #[test]
    fn rejects_wrong_release_metadata() {
        for (field, mutate) in [
            (
                "rust_version",
                (|package: &mut PackageMetadata| {
                    package.rust_version = Some("1.99.0".to_string());
                }) as fn(&mut PackageMetadata),
            ),
            ("license", |package: &mut PackageMetadata| {
                package.license = Some("MIT".to_string());
            }),
            ("version", |package: &mut PackageMetadata| {
                package.version = "9.9.9".to_string();
            }),
        ] {
            let mut metadata = synthetic_metadata();
            let package = metadata
                .workspace_packages
                .iter_mut()
                .find(|package| package.name == "xbrlkit-stream")
                .expect("xbrlkit-stream fixture");
            mutate(package);
            let error = validation_error(&metadata);
            assert!(
                error.contains("publishable package xbrlkit-stream") && error.contains(field),
                "expected {field} violation naming xbrlkit-stream, got: {error}"
            );
        }
    }

    #[test]
    fn rejects_non_namespaced_public_name() {
        let mut metadata = synthetic_metadata();
        let package = metadata
            .workspace_packages
            .iter_mut()
            .find(|package| package.name == "xbrlkit-stream")
            .expect("xbrlkit-stream fixture");
        package.name = "stream-unscoped".to_string();
        let error = validation_error(&metadata);
        assert!(
            error.contains("publishable package stream-unscoped is not in the xbrlkit- namespace"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn records_restricted_publish_registries() {
        let mut metadata = synthetic_metadata();
        let package = metadata
            .workspace_packages
            .iter_mut()
            .find(|package| package.name == "xbrlkit-stream")
            .expect("xbrlkit-stream fixture");
        package.publish = Some(vec!["custom-registry".to_string()]);
        let inventory =
            validate_metadata(&metadata).expect("restricted publish remains publishable");
        let stream = inventory
            .publishable
            .iter()
            .find(|package| package.name == "xbrlkit-stream")
            .expect("xbrlkit-stream record");
        assert_eq!(
            stream.publish_registries,
            Some(vec!["custom-registry".to_string()])
        );
    }

    #[test]
    fn parses_publish_null_and_empty_array_from_json() {
        let json = serde_json::json!({
            "workspace_members": ["pkg-public", "pkg-private"],
            "packages": [
                {
                    "id": "pkg-public",
                    "name": "xbrlkit-cli",
                    "version": EXPECTED_VERSION,
                    "license": "AGPL-3.0-or-later",
                    "repository": "https://github.com/EffortlessMetrics/xbrlkit",
                    "rust_version": "1.100.1",
                    "publish": null
                },
                {
                    "id": "pkg-private",
                    "name": "xtask",
                    "version": EXPECTED_VERSION,
                    "license": "AGPL-3.0-or-later",
                    "repository": "https://github.com/EffortlessMetrics/xbrlkit",
                    "rust_version": "1.100.1",
                    "publish": []
                },
                {
                    "id": "external",
                    "name": "serde",
                    "version": "1.0.0",
                    "publish": null
                }
            ],
            "resolve": {
                "nodes": [
                    {
                        "id": "pkg-public",
                        "deps": [
                            {
                                "pkg": "pkg-private",
                                "dep_kinds": [
                                    { "kind": "dev", "target": null },
                                    { "kind": "build", "target": "cfg(unix)" }
                                ]
                            }
                        ]
                    }
                ]
            }
        });
        let metadata = Metadata::from_json(&json).expect("metadata JSON parses");
        assert_eq!(metadata.workspace_packages.len(), 2);
        let public = metadata
            .workspace_packages
            .iter()
            .find(|package| package.name == "xbrlkit-cli")
            .expect("public package");
        assert_eq!(public.publish, None);
        let private = metadata
            .workspace_packages
            .iter()
            .find(|package| package.name == "xtask")
            .expect("private package");
        assert_eq!(private.publish, Some(Vec::new()));
        let node = metadata
            .resolve_nodes
            .iter()
            .find(|node| node.id == "pkg-public")
            .expect("resolve node");
        assert_eq!(
            node.deps[0].dep_kinds,
            vec![
                ResolveDependencyKind {
                    kind: DependencyKind::Dev,
                    target: None,
                },
                ResolveDependencyKind {
                    kind: DependencyKind::Build,
                    target: Some("cfg(unix)".to_string()),
                },
            ]
        );
    }
}
