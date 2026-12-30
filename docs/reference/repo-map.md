# Package and import migration

Use the [alpha.4 quickstart](../../README.md) for registry installs. The
[publication record](../release-campaign/publication-2026-12-14-alpha4.md)
identifies the eleven packages released at `0.1.0-alpha.4`. Both the
[release workspace](https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/Cargo.toml)
and [0.1.0-alpha.5 workspace](../../Cargo.toml) use those public names.
See the [upgrade guide](../how-to/alpha5-migration.md) for lockfile precautions
and the changes to profiles, reports and command installation.

These tables track all 49 members of the
[original workspace](https://github.com/EffortlessMetrics/xbrlkit/blob/e4d941c11ceb753866548a6a6b920917959dc456/Cargo.toml)
through the [#133 source tree](https://github.com/EffortlessMetrics/xbrlkit/blob/ae4d934f49a5e0ac6afcb057922dc4daab631c45/Cargo.toml).
The #133 names describe manifests. Only five helpers reached the registry at
alpha.2.

Update both the Cargo dependency and its Rust imports. For example, replace
`validation-run` with `xbrlkit-validation` and import
`xbrlkit_validation::validate_html_members`. Cargo normally converts hyphens
to underscores. An explicit dependency alias controls the import instead.
#133 kept the old aliases except that `xbrlkit-core` had already become
`xbrlkit-rs` (`xbrlkit_rs`). There are no compatibility shims for removed
packages.

## Public packages

The last column gives an import root, module or representative export.
Directory names can differ from package names. For instance,
[`crates/xbrlkit-core`](../../crates/xbrlkit-core/Cargo.toml) builds
`xbrlkit-rs`, and the workspace aliases `xbrlkit-taxonomy-loader` as
`taxonomy-loader`. Use `xbrlkit_taxonomy_loader` with the unaliased dependency.

| Original package | Old import | #133 package | Destination package | Rust path |
| --- | --- | --- | --- | --- |
| `xbrlkit-core` | `xbrlkit_core` | `xbrlkit-rs` | `xbrlkit-rs` | `xbrlkit_rs` |
| `export-run` | `export_run` | `xbrlkit-export-run` | `xbrlkit-rs` | `xbrlkit_rs::export_json` |
| `oim-normalize` | `oim_normalize` | `xbrlkit-oim-normalize` | `xbrlkit-rs` | `xbrlkit_rs::to_json_value` |
| `diff-run` | `diff_run` | `xbrlkit-diff-run` | `xbrlkit-rs` | `xbrlkit_rs::diff_reports` |
| `xbrlkit-cli` | — | `xbrlkit-cli` | `xbrlkit-cli` | `xbrlkit_cli` |
| `corpus-fs` | `corpus_fs` | `xbrlkit-corpus-fs` | `xbrlkit-cli` | `xbrlkit_cli::corpus` |
| `xbrl-report-types` | `xbrl_report_types` | `xbrlkit-xbrl-report-types` | `xbrlkit-report-types` | `xbrlkit_report_types` |
| `receipt-types` | `receipt_types` | `xbrlkit-receipt-types` | `xbrlkit-receipts` | `xbrlkit_receipts` |
| `cockpit-export` | `cockpit_export` | `xbrlkit-cockpit-export` | `xbrlkit-receipts` | `xbrlkit_receipts::to_sensor_report` |
| `sec-profile-types` | `sec_profile_types` | `xbrlkit-sec-profile-types` | `xbrlkit-profiles` | `xbrlkit_profiles` |
| `xbrl-contexts` | `xbrl_contexts` | `xbrlkit-xbrl-contexts` | `xbrlkit-contexts` | `xbrlkit_contexts` |
| `xbrl-stream` | `xbrl_stream` | `xbrlkit-xbrl-stream` | `xbrlkit-stream` | `xbrlkit_stream` |
| `ixhtml-scan` | `ixhtml_scan` | `xbrlkit-ixhtml-scan` | `xbrlkit-inline` | `xbrlkit_inline` |
| `ixds-assemble` | `ixds_assemble` | `xbrlkit-ixds-assemble` | `xbrlkit-inline` | `xbrlkit_inline::assemble` |
| `taxonomy-types` | `taxonomy_types` | `xbrlkit-taxonomy-types` | `xbrlkit-taxonomy-types` | `xbrlkit_taxonomy_types::DtsDescriptor` |
| `taxonomy-dimensions` | `taxonomy_dimensions` | `xbrlkit-taxonomy-dimensions` | `xbrlkit-taxonomy-types` | `xbrlkit_taxonomy_types::DimensionTaxonomy` |
| `taxonomy-loader` | `taxonomy_loader` | `xbrlkit-taxonomy-loader` | `xbrlkit-taxonomy-loader` | `xbrlkit_taxonomy_loader` |
| `validation-run` | `validation_run` | `xbrlkit-validation-run` | `xbrlkit-validation` | `xbrlkit_validation` |
| `context-completeness` | `context_completeness` | `xbrlkit-context-completeness` | `xbrlkit-validation` | `xbrlkit_validation::completeness` |
| `dimensional-rules` | `dimensional_rules` | `xbrlkit-dimensional-rules` | `xbrlkit-validation` | `xbrlkit_validation::dimensional` |
| `duplicate-facts` | `duplicate_facts` | `xbrlkit-duplicate-facts` | `xbrlkit-validation` | `xbrlkit_validation::duplicate` |
| `efm-rules` | `efm_rules` | `xbrlkit-efm-rules` | `xbrlkit-validation` | `xbrlkit_validation::efm` |
| `numeric-rules` | `numeric_rules` | `xbrlkit-numeric-rules` | `xbrlkit-validation` | `xbrlkit_validation::numeric` |
| `taxonomy-dts` | `taxonomy_dts` | `xbrlkit-taxonomy-dts` | `xbrlkit-validation` | `xbrlkit_validation::dts` |
| `unit-rules` | `unit_rules` | `xbrlkit-unit-rules` | `xbrlkit-validation` | `xbrlkit_validation::unit` |

The original CLI was a binary only. Its executable is still `xbrlkit-cli`.
The `unit` module requires the `unit-rules` feature on `xbrlkit-validation`.
For optional network support,
enable `http` on `xbrlkit-taxonomy-loader` in alpha.4. The [support guide](../STATUS.md)
covers the facade, error handling, profile selection and parser limits.

## Workspace-only packages

These are private destinations in the alpha.4 workspace (18 members, seven
private). The first four rows shared the [synthetic EDGAR scaffold](https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/edgar-identity/src/lib.rs).
In alpha.5, `crates/edgar-identity` is outside the workspace, leaving 17 members
and six private tools. The [source facade](../../crates/xbrlkit-core/src/lib.rs)
now exposes the bounded submission importer. There is no public alpha.4
submission API.

| Original package | Old import | #133 package | Destination package | Rust path |
| --- | --- | --- | --- | --- |
| `edgar-identity` | `edgar_identity` | `xbrlkit-edgar-identity` | `xbrlkit-edgar` | `xbrlkit_edgar` |
| `edgar-sgml` | `edgar_sgml` | `xbrlkit-edgar-sgml` | `xbrlkit-edgar` | `xbrlkit_edgar` |
| `edgar-attachments` | `edgar_attachments` | `xbrlkit-edgar-attachments` | `xbrlkit-edgar` | `xbrlkit_edgar` |
| `filing-load` | `filing_load` | `xbrlkit-filing-load` | `xbrlkit-edgar` | `xbrlkit_edgar` |
| `scenario-contract` | `scenario_contract` | `xbrlkit-scenario-contract` | `xbrlkit-scenario-contract` | `xbrlkit_scenario_contract` |
| `scenario-runner` | `scenario_runner` | `xbrlkit-scenario-runner` | `xbrlkit-scenario-runner` | `xbrlkit_scenario_runner` |
| `xbrlkit-feature-grid` | `xbrlkit_feature_grid` | `xbrlkit-feature-grid` | `xbrlkit-feature-grid` | `xbrlkit_feature_grid` |
| `xbrlkit-bdd` | `xbrlkit_bdd` | `xbrlkit-bdd` | `xbrlkit-bdd` | `xbrlkit_bdd` |
| `xbrlkit-bdd-steps` | `xbrlkit_bdd_steps` | `xbrlkit-bdd-steps` | `xbrlkit-bdd-steps` | `xbrlkit_bdd_steps` |
| `xtask` | — | `xtask` | `xtask` | — |

`xtask` is a binary. Within the workspace, the dependency aliases
`scenario-contract` and `scenario-runner` retain the imports
`scenario_contract` and `scenario_runner`.

## Removed packages

Drop these dependencies and imports. The [first removal](https://github.com/EffortlessMetrics/xbrlkit/commit/8eaff816311a5537896e834daba950387d61c4c7)
and the [remaining removals](https://github.com/EffortlessMetrics/xbrlkit/commit/deb9a6559a1cd05e0a89c89eb424378b4d58dbe3)
left no replacement packages. The warning receipt helper
`xbrlkit_receipts::oracle_comparison_receipt` does not perform a comparison.
The historical alpha.2 archives for `xbrlkit-archive-zip`, `xbrlkit-calc11`,
`xbrlkit-conform`, `xbrlkit-corpus-fs` and `xbrlkit-edgar-identity` are
outside the supported cohort.

| Original package | Old import | #133 package |
| --- | --- | --- |
| `archive-zip` | `archive_zip` | `xbrlkit-archive-zip` |
| `calc11` | `calc11` | `xbrlkit-calc11` |
| `oracle-compare` | `oracle_compare` | `xbrlkit-oracle-compare` |
| `render-json` | `render_json` | `xbrlkit-render-json` |
| `render-md` | `render_md` | `xbrlkit-render-md` |
| `sec-http` | `sec_http` | `xbrlkit-sec-http` |
| `taxonomy-cache` | `taxonomy_cache` | `xbrlkit-taxonomy-cache` |
| `taxonomy-package` | `taxonomy_package` | `xbrlkit-taxonomy-package` |
| `xbrl-dimensions` | `xbrl_dimensions` | `xbrlkit-xbrl-dimensions` |
| `xbrl-linkbases` | `xbrl_linkbases` | `xbrlkit-xbrl-linkbases` |
| `xbrl-units` | `xbrl_units` | `xbrlkit-xbrl-units` |
| `xbrlkit-conform` | `xbrlkit_conform` | `xbrlkit-conform` |
| `xbrlkit-interop-tests` | `xbrlkit_interop_tests` | `xbrlkit-interop-tests` |
| `xbrlkit-test-grid` | `xbrlkit_test_grid` | `xbrlkit-test-grid` |
