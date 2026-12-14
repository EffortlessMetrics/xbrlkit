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

### Lane B — taxonomy transport/caching

_To be filled from lane report._

### Lane C — BDD harness/scenarios

_To be filled from lane report._

### Lane D — rules/validation/dimensional chain

_To be filled from lane report._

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

### Lane F — governance/security/contracts

_To be filled from lane report._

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
