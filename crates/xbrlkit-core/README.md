# xbrlkit-rs

The [alpha.4 quickstart](../../README.md) validates inline HTML, compares
reports and exports JSON on Rust 1.100.1 with an all-alpha.4 lockfile.
The facade pin alone permits incompatible siblings. See the
[lockfile guidance](../../docs/how-to/alpha5-migration.md#staying-on-alpha4)
before resolving or updating.

```toml
[dependencies]
xbrlkit-rs = "=0.1.0-alpha.4"
```

Import `xbrlkit_rs`. Supply a profile with `load_profile_from_workspace` or
`load_profile_from_strs`. For taxonomy loading, depend separately on
`xbrlkit-taxonomy-loader`. See the [migration map](../../docs/reference/repo-map.md).

## 0.1.0-alpha.5

When available in your registry, use this exact facade version.

```toml
[dependencies]
xbrlkit-rs = "=0.1.0-alpha.5"
```

Read the [upgrade guide](../../docs/how-to/alpha5-migration.md) before
reusing an existing profile or exchanging reports between versions.

The [submission example](src/lib.rs) uses the new `load_packaged_profile`,
`TaxonomyLoader`, `assemble_submission` and `validate_filing` exports.
Stage the filer’s schema and linkbases on disk and supply the referenced
taxonomies in a cache. The facade’s optional `http` feature enables downloads.

In both versions `export_json` returns a fallible projection of the internal
report. Context and unit IDs remain unresolved. See [support limits](../../docs/STATUS.md).
