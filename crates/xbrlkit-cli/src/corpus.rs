//! Local corpus read helper (folded from the former `xbrlkit-corpus-fs`).

use anyhow::Context;
use std::path::Path;

/// Read a UTF-8 file, adding the path to any failure context.
pub fn read_to_string(path: &Path) -> anyhow::Result<String> {
    std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))
}
