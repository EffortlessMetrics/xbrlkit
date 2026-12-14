# Backlog integration ledger — 0.1.0-alpha.2 release campaign

Date: 2026-12-14. Branch: `chore/prefix-unpublished-crates`.
Checkpoint of pre-integration qualified tree: `checkpoint/pre-backlog-integration` (= `ae4d934`).
Vehicle PR: #133 (open, needs human review; CI running).

## Publication receipts (halted campaign — DO NOT CONTINUE without authorization)

Authorized publication was halted by rate limiting (`crates.io` 429: new-crate
throttle until 2026-12-14T02:27:08Z) and then by direction change (backlog +
reduction must land first). Per-crate log: `publish-receipts.jsonl`
(kept with campaign notes, not committed).

| Crate | Version | Status |
|---|---|---|
| xbrlkit-archive-zip | 0.1.0-alpha.2 | PUBLISHED, registry-verified |
| xbrlkit-calc11 | 0.1.0-alpha.2 | PUBLISHED, registry-verified |
| xbrlkit-conform | 0.1.0-alpha.2 | PUBLISHED, registry-verified |
| xbrlkit-corpus-fs | 0.1.0-alpha.2 | PUBLISHED, registry-verified |
| xbrlkit-edgar-identity | 0.1.0-alpha.2 | PUBLISHED, registry-verified |

Note: `xbrlkit-archive-zip` and `xbrlkit-calc11` are in the #363 removal
set. If the reduction lands, these registry entries become orphaned;
decide yank-vs-leave explicitly (no yank performed).

## PR dispositions

Disposition key: integrate-as-written | repair-and-integrate |
consolidate | superseded (with evidence) | reject (with evidence) |
defer (with reason).

### Lane A — crate reduction (#363, #354, #495, #396)

INTEGRATED 2026-12-14 (commit: reduction train).

- #354 remove CLI `render-md` dep — integrated as-written (one line).
- #363 remove 9 placeholders — integrated with re-cut manifest edits
  (alpha.2 + `package =` alias form). All nine verified placeholder-grade
  with zero reverse deps before deletion.
- #495 delete `render-md` stub — integrated (dir + manifest lines).
- #396 inventory — REGENERATION DEFERRED: the table needs a fresh
  zero-reverse computation on the reduced tree; the stale-names version
  was not merged. Follow-up before release.
- #299 / #311 — confirmed already closed, superseded by #363. No action.
- Result: 49 -> 39 members, 41 -> 31 publishable.
- Registry: `xbrlkit-archive-zip` + `xbrlkit-calc11` v0.1.0-alpha.2 remain
  orphaned on crates.io. Decision: LEAVE (alpha, no dependents, yank
  solves nothing). Nothing further publishes under removed names.

### Lane B - taxonomy transport/caching

INTEGRATED (commit: taxonomy hardening train, lib core).
- #435 xml_util.rs dedup (extract_namespaces/resolve_path/base_dir_from_path
  + 12 tests) ported verbatim; schema.rs/linkbase.rs rewired; plus the
  #366/#352 micro-hunks (Self:: normalization, qname move, domain_qname let).
- #386 cache hash: DefaultHasher replaced with SHA-256 (stable across
  processes/releases — the hasher choice is load-bearing for a disk cache),
  + deterministic vector test.
- #401 lib core ported: per-load `visited.clear()` (fixes loader-reuse
  no-op), cache_hits/loaded_schemas tracking + accessors, offline_contents
  seam + 4 unit tests. BDD scenario slices deferred.
- #436 transport seam ported adapted: HttpResponse/HttpTransport/
  ReqwestTransport/TestTransport; ReqwestTransport preserves resolver,
  no_proxy, redirect policy, content-length fast path, capped reads,
  UTF-8 handling; + 4 transport tests.
- #387: SUPERSEDED BY DESIGN (conflicts with ADR-008 hybrid model).
  #400: DEFERRED (one call site does not justify a tracing dependency).

### Lane C - BDD harness/scenarios (partial: #390, #374+#372, #370)

INTEGRATED: #390 BddWorldState rename; #374 split of
handle_parameterized_assertion into 6 family handlers (+ #372
ensure_empty_findings centralized across all 4 empty-assertion sites,
4 taxonomy no-op stubs merged); alpha-check green (47 scenarios).
REJECTED: #370 per-scenario wall-clock timings in receipts (violates
determinism invariant); #351 DIM de-activation (opposite of tree).
DEFERRED: #279 god-object refactor (blast radius, zero functional gain).
Pending: #389 + #380 (joint regen), #403 (after #389), #417 (after #403),
#371 caution review, #247 salvage slices.
DONE this train: #426 negative-value BDD seam (all 5 NEGATIVE scenarios
pass; @alpha-candidate); Batch B (#367 quoted parsing, #368 prefix
or_else merge, #382 test_fixtures module, #383 load_fixture_schema;
#433 closed as duplicate of #368). #371 DEFERRED (needs the
writer-invalidation audit; perf-only).
DONE this train: real taxonomy structure assertions (#247 salvage:
parent-child, value types, XSD validity, hypercubes checked against
the loaded taxonomy; fixture enriched); fallible streaming numeric
inputs.

### Lane D - rules/validation/dimensional chain

INTEGRATED 2026-12-14 (commit: dimensional refactor train).
- Chain #395 -> #422 -> #424 -> #425 -> #494 landed as one squashed
  concept in constructor style: findings.rs (5 helpers), validate.rs
  (context/member validation), typed_values.rs (validators), result.rs
  (aggregation), tests.rs (moved + imports). #344's `ok_or_else` fix
  baked in (no contains_key + unwrap pair); #384 Gregorian calendar
  validation (is_valid_iso_date/days_in_month/is_leap_year) + 4 tests;
  #426 handlers NOT in this train (BDD seam, separate).
- #360 share sanitize helper: `sanitize_rule_id_component` in
  xbrl-report-types, privates removed from efm-rules + numeric-rules.
  #427 (new xbrlkit-utils crate) rejected: contradicts crate reduction.
- 22 dimensional-rules tests green (17 moved + #344 test + 3 calendar
  tests + descendant test).
- #356 scientific notation (follow-up commit): fixed sign error
  (decimals + e), hardened malformed/overflow/i32::MIN paths, 7 unit
  tests, 5 BDD scenarios (011-015) + fixtures + sidecars, refreshed 4
  stale scenario expectations to the actual `fs-0637-` rule ID (they
  were failing before this campaign). Grid 73 scenarios; DECIMAL ACs
  fully green (7+8).

### Lane E - dependencies/CI/docs (dep slice)

INTEGRATED 2026-12-14 (commit: dep-cleanup train).

- #475 (unit-rules serde), #491 (validation-run context-completeness edge),
  #492 (dimensional-rules serde+thiserror), #391 (receipt-types +
  scenario-contract serde_json), #394 (xbrl-stream thiserror 1.0 ->
  workspace 2.0), #405 (xtask 5 unused deps) — all six integrated as
  manifest one-liners with a single lockfile regen. thiserror 1.x fully
  evicted from the graph. Verified zero source references before each cut.
- #355 folded in: xbrl-stream dropped async-tokio feature, tokio dev-dep,
  xbrl-report-types dep (all verified unused).
- Remaining Lane E items (CI #359, bench #408/#409, CLI #448/#369,
  export-run #358) pending in later trains.

### Lane F - governance/security/contracts

PARTIAL (commit: fixture-path security).
- #378 + #472 MERGED into one implementation (never merge both: same
  SCN-XK-WORKFLOW-007): fallible strip_prefix with actionable context,
  lexical ParentDir rejection, canonical containment via nearest-existing
  ancestor with fail-closed lexical fallback, root-symlink check;
  handle_then gains (world, scenario, step) + rejection Then arm;
  new SCN-XK-WORKFLOW-007/AC-XK-WORKFLOW-005 scenario + sidecar + ledger
  + golden (67 scenarios); 5 unit tests incl. a real symlink-escape test.
- #497/#498: DEFER (external activation prerequisites unverified).
- Lane F merge candidates integrated: #470 single-quote ixhtml attrs
  (+fixture variant proven by BDD), #406 fallible xbrl-stream tests +
  malformed-XML test, #364 Errors docs, #375 panic-free context tests,
  #353 LazyLock regex cache + behavior test, #385 corpus-fs read_to_string
  centralization (bdd + feature-grid sites), #397 oracle receipt factory,
  #357 streaming threshold cleanup + overflow tests, #362-salvage
  (efm-rules 4 sites + new validation_findings BDD scenario, grid 68).
- #356 numeric scientific notation: pending (own train).
- #398 (Period unification): HOLD. #403 (selector centralization): HOLD
  pending #389.

### Lane G — coverage tests + plans bulk triage

_To be filled from lane report._

## Counts

- Workspace members before: 49 (41 publishable + 8 unpublished).
- Published during halted run: 5 (see above).
- After integration: _to be recorded_.

## Remaining external prerequisites

- PR #133 human review + merge (branch protection requires review).
- Publication + tag + GitHub release: explicitly unauthorized until the
  integrated candidate is qualified.
