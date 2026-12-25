# Alpha.5 release plan

Start from [#524](https://github.com/EffortlessMetrics/xbrlkit/pull/524) and the
[scenario ledger](../specs/spec_ledger.yaml). Keep the
[alpha.4 packages](../docs/release-campaign/publication-2026-12-14-alpha4.md)
installable. The target is a reproducible verdict for a single inline primary
in an SEC submission, offline, with the bundled `sec/efm-77/opco` rules and a
local taxonomy cache. The verdict covers selected rules only.

## Integration order

1. **Submission and CLI.** Bring the shared report and header types into the
   facade, preserve co-registrants, warn for a count shortfall in a terminated
   submission and fail on truncation or unsupported inline layouts. Show these
   outcomes in text and JSON. Check `AC-XK-MANIFEST-001`, CLI exit codes, the
   facade, both pinned filings and the packaged profile.
2. **Taxonomy, contexts and stream.** Combine loader I/O and definition graph
   changes with namespace-aware contexts and the plain instance reader.
   Check both HTTP feature states, domain membership, defaults, typed values,
   local path confinement, malformed input and the streaming scenarios.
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
cargo xtask package-check
cargo xtask publish-plan
cargo audit
cargo deny check
cargo publish --workspace --dry-run --locked --registry crates-io
```

Confirm the eleven-package set against the registry, exercise the installed
CLI outside the checkout, and build an external facade consumer. Tag only
the verified commit. After publication verify registry checksums, VCS commit
IDs and fresh registry consumers. Record the result under
[release-campaign](../docs/release-campaign/).

Before publication, revert a failing group via a reviewed PR or repair it
before advancing. Uploads are not atomic. After an interruption check the
registry and dry-run only missing packages before resuming. Fix published
defects in a new version. Keep full EFM conformance, complete dimensional
validation, multi-document inline assembly and broad oracle parity outside
this release.
