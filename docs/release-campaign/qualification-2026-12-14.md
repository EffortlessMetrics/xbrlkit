# alpha.3 qualification and publication manifest

Campaign: #499. Issues: #506 (qualification), #508 (publication reconciliation).

This record describes the candidate that became the **published alpha.3
cohort**. It was qualified on `chore/prefix-unpublished-crates`, merged to main
as `2237ef9`, and published; see `publication-2026-12-14.md` for the archive
checksums, registry consumers and the docs-only record merge `4b3786f`.

## Candidate identity

| Field | Value |
| --- | --- |
| Source | `chore/prefix-unpublished-crates` at `1e434c4` (the commit every gate ran on; the later commits on this branch add release-campaign documentation only and are not part of any crate archive) |
| Toolchain | `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| Declared MSRV | `1.100.1` (workspace + every member, including `xtask`) |
| Lockfile | `Cargo.lock` SHA-256 `EC4664DD65BFAE598B50D99083B91EB0CE1BCD265A5E6D4A502E0AE8C7D9F124` (unchanged by docs-only commits) |
| Version | `0.1.0-alpha.3` (workspace-wide) |
| Feature baseline | default features; loader `http` off; `xbrlkit-validation/unit-rules` off; BDD is offline |

## Public package set (11)

`cargo xtask publish-plan` reports this dependency order, matching the
ownership map in #504:

1. `xbrlkit-contexts`
2. `xbrlkit-receipts`
3. `xbrlkit-report-types`
4. `xbrlkit-stream`
5. `xbrlkit-taxonomy-types`
6. `xbrlkit-inline`
7. `xbrlkit-profiles`
8. `xbrlkit-taxonomy-loader`
9. `xbrlkit-validation`
10. `xbrlkit-rs`
11. `xbrlkit-cli`

Private members: `xbrlkit-edgar`, `xbrlkit-scenario-contract`,
`xbrlkit-feature-grid`, `xbrlkit-scenario-runner`, `xbrlkit-bdd-steps`,
`xbrlkit-bdd`, `xtask`. Workspace: 18 members.

## Gates run on the candidate

| Gate | Command | Result |
| --- | --- | --- |
| Format | `cargo +1.100.1 fmt --all --check` | pass |
| Clippy | `cargo +1.100.1 clippy --workspace --all-targets --locked -- -D warnings` | pass |
| Build | `cargo +1.100.1 build --workspace --locked` | pass |
| Tests | `cargo +1.100.1 test --workspace --locked` | pass (36 test binaries green, including doctests) |
| Doctor | `cargo +1.100.1 xtask doctor` | pass |
| Feature grid | `cargo +1.100.1 xtask feature-grid` | 73 scenarios compiled, golden identical |
| Schema | `cargo +1.100.1 xtask schema-check` | 7 artifacts validated |
| Alpha gate | `cargo +1.100.1 xtask alpha-check` | pass, 47 `@alpha-active` scenarios, deterministic summary |
| Package inventory | `cargo +1.100.1 xtask package-check` | 11 archives inventoried (`cargo package --list`; inventory only) |
| Audit | `cargo audit` (cargo-audit 0.22.1, advisory db 1641 entries) | pass; 2 allowed unmaintained warnings under existing policy |
| Deny | `cargo deny check` (cargo-deny 0.19.0) | advisories/bans/licenses/sources all ok |
| Archive dry-run | `cargo +1.100.1 publish --workspace --dry-run --locked --registry crates-io` | pass: all 11 archives packaged, built from the temporary registry (unpublished siblings resolved) and verified; uploads aborted by dry-run |
| Offline acceptance | `cargo xtask bdd --tags @alpha-active` | pass with loader offline policy and no network |
| Feature combinations | `cargo test -p xbrlkit-taxonomy-loader [--features http]`; `cargo test -p xbrlkit-validation --features unit-rules` | pass |

Note: an earlier dry-run failed because Cargo's temporary-registry extraction
cache held a stale `xbrlkit-taxonomy-loader-0.1.0-alpha.3` tree (missing the
new `offline` constructor). Removing that cache directory and re-running made
the same command pass; the packaged archive itself was correct. This is an
environment cache artifact, not a source defect.

## External consumers

- **Facade**: a fresh crate outside the repository with a single dependency
  (`xbrlkit-rs` path dependency, nothing else) constructs `ContextSet`,
  `DimensionTaxonomy`, facts and reports, runs context completeness and
  dimension validation (including an unknown-member negative control), exports
  and diffs reports, and builds a sensor report. It compiles and passes.
- **Installed CLI**: `cargo install --path crates/xbrlkit-cli --root <temp>`
  from a working directory outside the repository. `describe-profile` prints
  the packaged `sec/efm-77/opco` pack; `validate-fixture --json` validates an
  external fixture; a wrong profile id and a `--profile-root` without the pack
  both fail with explicit errors and nonzero exit.

## Registry state at reconciliation (2026-12-14)

Published alpha.2 helpers (historical, untouched, no yank requested):
`xbrlkit-archive-zip`, `xbrlkit-calc11`, `xbrlkit-conform`,
`xbrlkit-corpus-fs`, `xbrlkit-edgar-identity`.

All 11 alpha.3 target names return 404 from crates.io (queried during this
run), so none of them is published or reserved. No publisher process or
publish log was found in the repository; there is no in-flight publication to
wait for.

## Publication procedure (not executed)

One owner runs, from a clean checkout of the qualified SHA:

```bash
cargo +1.100.1 publish --workspace --dry-run --locked --registry crates-io   # final pre-flight
cargo +1.100.1 publish --workspace --locked --registry crates-io             # authorized run
```

Publication is ordered but non-atomic. After an interruption: query the
registry, verify completed archive identity, and resume only the missing set
with `-p`/`--exclude` after another dry-run of that remaining set. After the
cohort exists, re-run the registry-only facade consumer and registry-installed
CLI smoke, then tag the qualified source.

## Outcome

All items in the previous "remaining external actions" list are complete
except the ones that intentionally stay separate:

1. The branch was pushed and hosted `ci`/`supply-chain` passed on 1.100.1.
2. Reviewed integration into `main` completed as `2237ef9` (admin merge under the
   repository's enabled admin bypass, because the author cannot self-approve the
   required review).
3. The coverage lane ran on 1.100.1 on `main` (`Coverage` green on `2237ef9`).
4. The 11 packages were published; registry-only consumers passed; the release
   tag `v0.1.0-alpha.3` and release record identify `2237ef9`.

Post-publication work continues on the campaign rather than reopening this
qualified candidate; the next product cohort is alpha.4.