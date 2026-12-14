# alpha.4 qualification and verdict (2026-12-14)

Candidate: `main` at `e275f15` (merge of #515, expanded-name identity). alpha.3 remains published at `2237ef9` and is untouched.

## Completed on this candidate

- **Expanded-name identity**: `ExpandedName` in `xbrlkit-report-types`; schema/linkbase keys by namespace URI + local; locators resolve actual schema element IDs; contexts resolve QNames at their source with explicit `?prefix:local` for unresolved prefixes; dimensional validation consumes canonical keys with an end-to-end three-prefix regression and a same-local/different-namespace negative control.
- Exact direct scenario-ID reconciliation, authoritative grid modes/tags, sensor/receipt contract schema with negative control, fallible export, restored EDGAR/receipt characterizations, redacted loader diagnostics, bounded DNS preflight pool (fail-closed), offline package-readiness inventory, CI push/PR deduplication.

## Qualification evidence (local, exact candidate)

- fmt, clippy `-D warnings`, `test --workspace --locked` (36 green binaries), doctor, feature-grid (73, golden unchanged), schema-check (8), alpha-check (37 bdd + exact 10 direct IDs), package inventory (11), audit (2 allowed unmaintained warnings, unchanged policy), deny.
- Loader tests with and without `--features http`; validation with `--features unit-rules`.
- Native workspace dry-run: `cargo +1.100.1 publish --workspace --dry-run --locked --registry crates-io` verified all 11 archives. A stale Cargo temporary-build cache (artifacts newer than re-extracted tarballs) caused one false failure; after clearing that cache the same command passed. No source change was involved.
- External facade consumer builds against the fallible export API and the expanded-name-aware dimensional validation.
- Hosted `check`/`supply-chain` green on #515.

## Verdict

**alpha.4 is not yet release-ready.** Product correctness for the remaining blocker (expanded-name identity) is complete on `e275f15`, but these specified obligations remain open and must not be waived for publication:

1. One bounded process-wide resolver service for preflight **and** connect-time resolution, with saturation/timeout/teardown tests (connect-time still uses `spawn_blocking`).
2. Package readiness driven by authoritative Cargo metadata and the workspace graph (current offline handler scans manifest lines and omits `xtask`).
3. #229 bounded BDD decomposition with isolation regressions.
4. #506 final qualification wrap-up (CI efficiency is done) and closing #218/#229/#506 with evidence.

alpha.4 publication remains withheld until those are integrated and the exact candidate re-qualified on Rust 1.100.1.
## Final outcome

The four open obligations were completed in #517 (`45dee33`): unified bounded resolver, metadata package readiness, #229 decomposition, #506 qualification. The candidate was published at `0.1.0-alpha.4` from `45dee33`; checksums and registry consumers are recorded in `publication-2026-12-14-alpha4.md`. The earlier "not ready" verdict is superseded by that delivery.