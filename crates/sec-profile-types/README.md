# xbrlkit-profiles

Load SEC profile data with the published alpha.4 library.

```toml
[dependencies]
xbrlkit-profiles = "=0.1.0-alpha.4"
```

Use `load_profile_from_workspace(root, id)` for `<root>/profiles/<id>/` or
`load_profile_from_strs` for in-memory data. `ProfilePack::default()` has no
configured SEC rules. The [alpha.4 CLI](../xbrlkit-cli/README.md) embeds
`sec/efm-77/opco` and accepts an explicit `--profile-root` override.

When the new version is available in your registry, use the following pin.

```toml
[dependencies]
xbrlkit-profiles = "=0.2.0-alpha.5"
```

[Migrate saved packs](MIGRATION.md) before checking filings.
The 0.2.0-alpha.5 library adds
[`load_packaged_profile("sec/efm-77/opco")`](src/packaged.rs).
