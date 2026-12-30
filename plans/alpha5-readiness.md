# 0.1.0-alpha.5 release plan

Start from [#524](https://github.com/EffortlessMetrics/xbrlkit/pull/524) and the
[scenario ledger](../specs/spec_ledger.yaml). Alpha releases can break
compatibility. Record the impact on the
[alpha.4 packages](../docs/release-campaign/publication-2026-12-14-alpha4.md).
The target is a reproducible verdict for a single inline primary
in an SEC submission, offline, with the bundled `sec/efm-77/opco` rules and a
local taxonomy cache. The verdict covers selected rules only.

The candidate keeps [the eleven public names](../docs/reference/repo-map.md)
and pins internal requirements to `=0.1.0-alpha.5`. See the
[upgrade guide](../docs/how-to/alpha5-migration.md) for application changes
and the [evidence limits](../docs/STATUS.md) for the current v77 scope.
The steps below describe the integration plan. Publication requires a separate
decision on the final reviewed commit.

## Integration order

1. **Submission and CLI.** [#525](https://github.com/EffortlessMetrics/xbrlkit/pull/525)
   brought the shared report and header types into the
   facade, preserved co-registrants and added a warning for a shortfall when
   the submission ends with its closing marker. A truncated shortfall or
   unsupported inline layout fails. Check both manifest scenarios, CLI exit codes, the
   facade, both pinned filings and the packaged profile.
2. **Taxonomy, contexts and stream.** Review in two PRs.
   - [#526](https://github.com/EffortlessMetrics/xbrlkit/pull/526) integrates
     loader I/O and definition networks. Check both HTTP
     feature states, local path confinement, defaults, typed values, the two
     pinned submissions and `@REQ-XK-TAXONOMY-LOADER`. Check the string-valued
     domain map and the additional domains on the selected source.
     Include a negative control for excessive sibling references and check
     membership across roots, roles and namespace-free schema includes.
   - Then integrate namespace-aware contexts and the plain instance reader.
     Check malformed inputs, member placement, the default namespace and
     streaming scenarios. Keep the inline filing path separate.
3. **Filing verdict.** Combine inline extraction and transforms with numeric,
   duplicate and profile rules. Check nested and hidden tags, genuine negative
   counts versus account balances, non-annual forms, nil and blank facts,
   namespace and header checks, and both corpus manifests. Recheck real
   10-K, 10-Q and 8-K submissions outside the synthetic suite. Disclose
   unchecked hypercube constraints and unsupported formats in the result.
4. **Qualification.** Reconcile the BDD, schema and xtask changes. Exercise
   declared scenarios and failure receipts. Pin sibling requirements, inspect
   archives and update the installation, migration and support documentation.
   Keep the release workflows and the local commands below in agreement.

## Evidence and recovery

For each group run focused tests, format, lint, the relevant acceptance
criteria and integration checks. Before upload, on clean merged source with
Rust 1.100.1, run the following and verify hosted checks.

```sh
cargo metadata --locked --format-version 1
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --workspace --locked
cargo test --workspace --locked
cargo xtask alpha-check
cargo xtask bdd --tags @SCN-XK-WORKFLOW-006
cargo xtask package-check
cargo xtask publish-plan
cargo audit
cargo deny check
cargo publish --workspace --dry-run --locked --registry crates-io
```

Stage the eleven actual archives in a disposable registry alongside the
published alpha.4 archives. Verify source IDs, checksums and exact sibling
requirements, including renamed and development dependencies. At each
dependency-closed subset, exercise the visible alpha.5 packages from
outside the workspace. Fresh and retained alpha.5 consumers must resolve
only alpha.5 siblings. Test the facade upgrade from an alpha.4 lockfile.

Record the exact alpha.4 facade's fresh, retained and full-update outcomes
separately. The published requirements can admit incompatible siblings.
Mixed-alpha builds and verdicts are unsupported. Document failures and
distinguish a configuration refusal from a missing-fact verdict.
Install the CLIs in separate roots. With alpha.5, require a configuration
failure for the unmodified alpha.4 pack, then verify the migrated pack
against the embedded one. Check the correct namespace and a same-local-name
negative control as well as the pinned 10-Ks and their failure controls.
Run the [non-annual replay](#quarterly-and-current-report-replay) against
both the embedded and migrated packs.
Use `cargo xtask publish-plan` for order. The taxonomy loader must be
available before packaging validation because of a development dependency.
For recovery, read the visibility bits in `cargo xtask publish-plan` order.
Of 76 runtime-closed sets, 75 also satisfy the packaging dependencies.
At `11111110000` do not add validation by itself. That would produce
`11111110100` with validation present and the loader absent. This state
can satisfy runtime resolution but fails the packaging prerequisite.
Verify all visible checksums and restore the missing loader first.
A complete cohort needs no uploads.

After authorization, publish the qualified commit, check registry checksums
and VCS commit IDs, then run a
fresh registry consumer and CLI installation. Only then tag that commit
and create the GitHub prerelease. Record the result under
[release-campaign](../docs/release-campaign/).

Before publication, revert a failing group via a reviewed PR or repair it
before advancing. Uploads are not atomic. After an interruption check the
registry and dry-run only missing packages before resuming. Fix published
defects in a new version. Keep full EFM conformance, complete dimensional
validation, multi-document inline assembly and broad oracle parity outside
this release.

## Quarterly and current report replay

The [two Apple receipts](../docs/release-campaign/alpha5-forms.json) include
SEC source links and SHA-256 digests of the complete submissions, primary
payloads, embedded filed XML and original CLI JSON. Use unmodified copies
of the two complete `.txt` files in one local directory. Keep the original
filenames and line endings. Set `CLI` to the installed alpha.5 executable,
`SUBMISSIONS` to that directory and `MIGRATED` to a copy of the alpha.4
profile root with [both data changes](../crates/sec-profile-types/MIGRATION.md).
From the checkout run these commands with Python 3.12 on Linux.

```sh
python3 scripts/check-alpha5-forms.py "$CLI" "$SUBMISSIONS"
python3 scripts/check-alpha5-forms.py "$CLI" "$SUBMISSIONS" --profile-root "$MIGRATED"
```

Check the installer receipt and the printed CLI SHA-256 to establish
which build ran. The check uses a copy of the Boot Barn taxonomy cache. It does
not download filings or allow the CLI to fetch schemas. The 10-Q should
return 845 facts and the 8-K should return 40, both with exit 0. Replacing
the only `name="dei:DocumentType"` with `name="aapl:DocumentType"` in
each copy must retain the fact count and produce exactly one error,
`SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE`, with exit 1. The checker verifies
all four CLI outputs byte for byte against their recorded hashes.
These pins cover this release check. JSON formatting can change between
versions. A successful replay does not establish full SEC compliance.
