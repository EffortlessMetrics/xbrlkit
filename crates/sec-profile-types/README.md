# xbrlkit-profiles

## Existing alpha.4 applications

Pinning the alpha.4 profile library alone can select alpha.5 taxonomy types.
Keep a verified all-alpha.4 application lockfile and build with `--locked`.
See the [upgrade guide](https://github.com/EffortlessMetrics/xbrlkit/blob/ab80aa924e1947e23b8b08e4f192a79789302bf9/docs/how-to/alpha5-migration.md).

Use `load_profile_from_workspace(root, id)` for `<root>/profiles/<id>/` or
`load_profile_from_strs` for in-memory data. `ProfilePack::default()` has no
configured SEC rules. The [alpha.4 CLI](https://github.com/EffortlessMetrics/xbrlkit/blob/ab80aa924e1947e23b8b08e4f192a79789302bf9/crates/xbrlkit-cli/README.md) embeds
`sec/efm-77/opco` and accepts an explicit `--profile-root` override.

## 0.1.0-alpha.5 dependency

When the new version is available in your registry, use the following pin.

```toml
[dependencies]
xbrlkit-profiles = "=0.1.0-alpha.5"
```

[Migrate saved packs](MIGRATION.md) before checking filings.
The 0.1.0-alpha.5 library adds
[`load_packaged_profile("sec/efm-77/opco")`](src/packaged.rs).
