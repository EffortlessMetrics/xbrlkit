//! Shared helpers used across scenario phase handlers.

use anyhow::Context;
use scenario_contract::ScenarioRecord;
use scenario_runner::ScenarioExecution;
use std::path::Path;

use crate::World;

pub(crate) fn execution(world: &World) -> anyhow::Result<&ScenarioExecution> {
    world
        .execution
        .as_ref()
        .context("scenario step requires a prior execution")
}

pub(crate) fn assert_declared_inputs_match(
    world: &World,
    scenario: &ScenarioRecord,
) -> anyhow::Result<()> {
    if let Some(profile_id) = &world.profile_id
        && scenario.profile_pack.as_deref() != Some(profile_id.as_str())
    {
        anyhow::bail!("declared profile pack does not match scenario metadata");
    }

    if !world.fixture_dirs.is_empty() {
        let fixture_root = world.repo_root.join("fixtures");
        let declared = world
            .fixture_dirs
            .iter()
            .map(|path| {
                let relative = path.strip_prefix(&fixture_root).with_context(|| {
                    format!(
                        "fixture path {} is outside repository fixture root {}",
                        path.display(),
                        fixture_root.display()
                    )
                })?;
                if relative
                    .components()
                    .any(|component| matches!(component, std::path::Component::ParentDir))
                {
                    anyhow::bail!(
                        "fixture path {} is outside repository fixture root {}",
                        path.display(),
                        fixture_root.display()
                    );
                }
                // Symlinks/junctions can smuggle an in-lexicon path outside
                // the root; resolve and re-check containment. Unresolvable
                // paths (e.g. negative-test fixtures) keep the lexical
                // verdict — they fail later at first read if truly missing.
                if !resolved_within_root(path, &fixture_root) {
                    anyhow::bail!(
                        "fixture path {} is outside repository fixture root {}",
                        path.display(),
                        fixture_root.display()
                    );
                }
                Ok(relative.to_string_lossy().replace('\\', "/"))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        if declared != scenario.fixtures {
            anyhow::bail!("declared fixture directories do not match scenario metadata");
        }
    }

    Ok(())
}

/// Returns true when `path` resolves inside `root`.
///
/// Canonicalizes the nearest existing ancestor (so missing-leaf paths
/// still validate) and then applies any remaining `.`/`..` components
/// lexically: the base is already symlink-free, so popping real
/// directories is sound. When nothing on the path exists (negative-test
/// fixtures), falls back to the lexical verdict and rejects any path
/// containing `..`, failing closed.
pub(crate) fn resolved_within_root(path: &Path, root: &Path) -> bool {
    use std::path::Component;
    let Ok(canonical_root) = std::fs::canonicalize(root) else {
        return lexical_within_root(path, root);
    };
    let mut existing = path;
    let mut remainder = Vec::new();
    while !existing.exists() {
        match existing.parent() {
            Some(parent) => {
                if let Some(name) = existing.file_name() {
                    remainder.push(name.to_os_string());
                } else {
                    // `..` or root: cannot recover lexically, fail closed
                    // unless plain lexical containment holds without escapes.
                    return lexical_within_root(path, root);
                }
                existing = parent;
            }
            None => return lexical_within_root(path, root),
        }
    }
    let Ok(canonical_base) = std::fs::canonicalize(existing) else {
        return lexical_within_root(path, root);
    };
    let mut stack: Vec<std::ffi::OsString> = canonical_base
        .components()
        .map(|c| c.as_os_str().to_os_string())
        .collect();
    for component in remainder.into_iter().rev() {
        let as_path = Path::new(&component);
        let mut kinds = as_path.components();
        match kinds.next() {
            Some(Component::ParentDir) => {
                stack.pop();
            }
            Some(Component::CurDir) | None => {}
            Some(Component::Normal(_)) => stack.push(component),
            _ => return false,
        }
    }
    let root_stack: Vec<std::ffi::OsString> = canonical_root
        .components()
        .map(|c| c.as_os_str().to_os_string())
        .collect();
    stack.len() >= root_stack.len() && stack[..root_stack.len()] == root_stack[..]
}

/// Lexical containment: `path` is under `root` with no `..` escapes.
/// Used as the verdict when canonicalization is impossible. Fails closed:
/// any parent-directory component rejects the path outright.
fn lexical_within_root(path: &Path, root: &Path) -> bool {
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return false;
    }
    path.starts_with(root)
}
