# Changelog

## Unreleased

### 0.1.0-alpha.5 (unreleased)

- **Breaking alpha upgrade.** Upgrade the eleven packages together. Alpha.5 pins its sibling dependencies exactly. A fresh or updated alpha.4 dependency graph can still select incompatible alpha.5 siblings. Keep a known-good application lockfile or follow the [upgrade guide](docs/how-to/alpha5-migration.md).
- Add `xbrlkit-cli --version`. Install each CLI into its own root to keep both binaries.
- Scope annual and fiscal requirements by submission form. Saved operating-company profiles need the form mapping as well as the namespace bindings to match the embedded policy.
- Accept signed changes in accounts receivable and payable. Apply the count and headcount heuristic to local name components, including `countOfCustomers` and `EmployeeHeadcount`.
- Treat a cleared default namespace as unqualified HTML in both readers, including an explicit closing tag on an empty void element. Charge nested copies of resolved relative links against the member's URI expansion budget.
- Preserve escaped inline content and continuations in the supported cases. Resolve equivalent context and unit declarations for duplicate comparisons. Distinguish nil, language and conflicting values. An alpha.4 typed report round trip drops the new nil and language fields.
- Require complete ballot glyphs and English durations. Add the SEC state or province, exchange, filer category and week transforms. The HTTPS namespace alias is a Rust extension.
- Reject incomplete namespace maps before reporting missing required facts. Check filing evidence for DocumentType, CIK and period end under the [v77 operating-company profile](crates/sec-profile-types/MIGRATION.md). A current nil with an earlier usable duration can produce a stricter verdict. Read the [acceptance limits](docs/STATUS.md).

- Add an offline SEC submission-to-verdict CLI path with namespace-aware facts, pinned taxonomy inputs, and a profile-bound receipt. The pinned Apple and Boot Barn filings exercise selected rules; this is not a full EFM conformance claim.
- `validate-filing` validates only the primary document. A submission with inline XBRL in any other document, or with none at all, is refused as unsupported (exit code 2) and the documents are named. An inline filing fee exhibit only adds an `XBRL.INLINE.MEMBER_NOT_VALIDATED` warning.
- A complete EDGAR submission with fewer documents than its header declares now carries a count warning. An unterminated shortfall or extra documents still fail. The CLI displays co-registrants and receipt notes in text mode.
- CLI exits with 0 for a completed run without errors, 1 for an error verdict and 2 when no result can be produced. Filing JSON identifies its schema as `filing.run` version `v1`.
- `FilingIdentity::registrants` lists every party in the submission header with its role, CIK and name.
- `load_packaged_profile` gives library users the `sec/efm-77/opco` profile. The packaged copy moved from `xbrlkit-cli` to `xbrlkit-profiles`.
- The facade re-exports `TaxonomyLoader`, `parse_contexts`, the text transforms and the error types of the functions it exports. Its new `http` feature, off by default, allows taxonomy downloads.
- `diff_reports` also compares unit, decimals, language and nil state. Each change line now starts with `-` (left only) or `+` (right only), and the receipt notes that context and unit ids are compared as written.
- `export_json` and `export_json_to` keep the cause of a failure in the error chain, so a caller can test for a broken pipe or full disk.
- The JSON export is documented as a dump of the internal report. It was called OIM before, but it never had that structure.
- Fragment scanning follows scoped namespace aliases and nested inline markup, including hidden elements. Only a schema-instance `nil` attribute marks a fact as nil. Text in comments and CDATA cannot introduce inline elements.
- The English month-name date transform requires a year and expands two-digit years. The SEC year duration transform converts fractional years into whole years, months and days.
- `DimensionTaxonomy::domains_for_dimension` iterates all domains. The first name remains in `dimension_domains` for alpha.4 compatibility. The remaining names are in `additional_dimension_domains`. New fields `dimension_defaults` and `dimension_members` record defaults and per-axis restrictions. Handle the new `DimensionValidationError::DefaultMemberReported` variant when matching errors.
- Domains follow the `domain-member` network of each link role: `domains` lists only the targets of `dimension-domain` arcs, not line items, and a domain is a member of itself unless `xbrldt:usable` is false. A dimension accepts only members that it reaches itself. Members are ordered by the number in `order`.
- `validate-filing` reports the default member of a dimension in a context as the error `XBRL.DIMENSION.DEFAULT_MEMBER_REPORTED`, so filings that passed in alpha.4 can now exit with 1.
- Taxonomy loader: definition linkbases are selected by role instead of filename, are also read when embedded in a schema, and bring in the schemas that their locators name. A taxonomy cache that was complete for alpha.4 can lack some of these documents and then fails offline with `XBRL.TAXONOMY.UNRESOLVED`; run once with `--allow-network` to add them.
- Definition arcs relate all locators that share their labels and retain exact decimal order for equivalence and traversal. A missing linkbase, over 1,000,000 relationships or over 256 MiB of expanded relationship data fails the load. `notAll` hypercubes no longer require dimensions. Their exclusions remain unchecked.
- Typed dimension values are checked against the type of the domain element that `xbrldt:typedDomainRef` names, so `Dimension::Typed::value_type` holds that type instead of the item type of the axis. Values of types that cannot be checked, such as `xs:QName`, `xs:anyURI` and restrictions with facets, are reported as `XBRL.DIMENSION.UNVERIFIED`.
- Definition locators resolve ids in the schema they name, and a schema without a target namespace takes that of the schema that includes it. An include of a schema with a different namespace is an error.
- Taxonomy discovery honors XML Base and encoded fragment IDs. A reference to an embedded linkbase selects that ID only. Each load is limited to 1,024 distinct requests and 256 MiB of XML across all document views. An unusable member stays excluded across all domain roots in the same axis role.
- `validate-filing` records a SHA-256 of the resolved taxonomy documents in the receipt, from the new `TaxonomyLoader::dts_digest`.
- Taxonomy loader: schema and linkbase references resolve as URIs to one canonical location, so circular imports through `..` terminate, mixed-case schemes and percent-encoded paths load, and equivalent URLs share a cache entry. References to UNC, device and `file:` locations are refused, import chains are limited to 128 schemas, and `TaxonomyLoader::with_local_root` confines a filed schema to its own attachments.
- Taxonomy cache: only a complete schema or linkbase is stored, and entries are written atomically. An error in a cached document names its URL and cache file. The loader no longer prints cache-write failures; read them from `TaxonomyLoader::cache_write_errors`. DNS failures are reported as failed requests, not as unsupported URLs.
- Taxonomy fetching: IPv6 addresses outside global unicast space, and NAT64 and 6to4 addresses that embed a private IPv4 address, are refused. The HTTP client is built by the first fetch, so cached and offline loaders work inside an async runtime. The `http` feature requires `reqwest` 0.12.5 or later.

### 0.1.0-alpha.4 - 2026-12-14 (published)

- Expanded-name identity: `ExpandedName` in `xbrlkit-report-types`; schema, definition-linkbase locators (resolved against actual element IDs) and instance context dimension/member QNames share canonical `{uri}local` identity. Dimensional names in taxonomy/contexts are canonical keys; unresolved prefixes stay `?prefix:local`.
- Fallible export: `export_json` returns `Result`; `export_json_to(writer)` propagates write/flush failures; CLI stdout errors propagate.
- Loader: single bounded process-wide resolver service for preflight and connect-time DNS (fail-closed deadlines, bounded queue/workers), no DNS on HTTP-disabled/offline paths, redacted diagnostics.
- Contracts: `sensor.report.v1` requires `sensor_id`/`inner_receipt` and validates artifacts/null hashes/notes with a negative control.
- Scenario contract: explicit `direct|bdd` modes, compiled lifecycle tags, authoritative selection and exact mode-specific executed-ID proof.
- Package readiness: metadata-driven validation of the 11/7 sets, release metadata and dependency closure.
- Harness: BDD phase-module decomposition with cohort/individual/repeat isolation regression.
### 0.1.0-alpha.3 - 2026-12-14 (published)

- Toolchain baseline moved to Rust stable **1.100.1** (MSRV, clippy policy, CI,
  release and coverage workflows); `anyhow`, `tokio` and `rustix` moved to
  advisory-fixed versions so `cargo audit` and `cargo deny check` pass.
- Package graph consolidated to **18 workspace members / 11 public packages**:
  `xbrlkit-report-types`, `xbrlkit-receipts`, `xbrlkit-profiles`,
  `xbrlkit-contexts`, `xbrlkit-stream`, `xbrlkit-inline`,
  `xbrlkit-taxonomy-types`, `xbrlkit-taxonomy-loader`, `xbrlkit-validation`,
  `xbrlkit-rs`, `xbrlkit-cli`. `xbrlkit-edgar` and the scenario/BDD tooling are
  private. Placeholder packages (`xbrlkit-test-grid`, `xbrlkit-interop-tests`,
  `xbrlkit-render-json`, `xbrlkit-conform`, `xbrlkit-corpus-fs`,
  `xbrlkit-cockpit-export`) are folded into their owners or removed.
- Streaming parser preserves text across entity/CDATA/comment/PI boundaries
  (per-event trimming removed) and now emits real context payloads (entity
  scheme/value, instant/duration periods) and unit measures.
- XBRL context identity is **case-sensitive** (XML `ID`/`IDREF`): a wrong-case
  `contextRef` is reported as a missing context.
- Taxonomy loader: `domain-member` arcs whose parent is a member now keep the
  parent link; typed dimensions parse from `xbrldt:typedDomainRef`; HTTP is an
  opt-in `http` feature and `TaxonomyLoader::offline()` refuses network access
  while still serving local paths, the cache and deterministic content.
- Acceptance evidence replaced: streaming scenarios parse a generated document
  through the production reader with bounded reads and assert exact handler
  output; six taxonomy scenarios load a real schema/linkbase/import fixture;
  cache and import observations come from the loader; every scenario runs in a
  fresh world; duplicate scenario IDs fail before dispatch.
- CLI uses its packaged profile by default and only reads a profile directory
  with an explicit `--profile-root`; `inspect-taxonomy` needs `--allow-network`
  to fetch remotely. The facade exports the context/taxonomy/DTS types needed to
  build a real workflow (verified with an external consumer crate).
- `cargo xtask package-check` now reports archive inventory rather than
  claiming archives were built; archive verification is
  `cargo publish --workspace --dry-run --locked --registry crates-io`.
## 0.1.0-alpha.2 - 2026-12-13

- Fixed `cargo fmt` and clippy (`manual_string_new`) gate failures so the exact CI lint commands pass.
- Updated `quick-xml` to 0.41, `serde_json` to 1.0.157, and the `reqwest`/`rustls`/`quinn`/`url` transitive tree to advisory-fixed versions; added a CI supply-chain job running `cargo audit` and `cargo deny check`, and widened `deny.toml` licenses to the locked permissive graph.
- Hardened taxonomy remote fetching: private/loopback hosts (IPv4, bracketed IPv6, IPv4-mapped IPv6, CGNAT/reserved/documentation ranges, trailing-dot `localhost.`), credentialed URLs, and DNS names resolving to non-public addresses are rejected before network I/O; every redirect target is re-validated (max 5); connections resolve through a custom DNS resolver that only yields public addresses (closing the validation-vs-connect rebinding window) with ambient proxies disabled; response bodies are streamed through a 10 MiB byte budget during transfer; cache filenames are URL hashes (optional host allowlist via `XBRLKIT_TAXONOMY_ALLOWED_HOSTS`).
- Restored quick-xml entity semantics in the streaming parser: text events are decoded then unescaped, entity references (`&amp;`, char refs) resolve instead of dropping, unknown entities error, and CDATA fact content is preserved literally; added regression tests.
- Made dimension BDD assertions load-bearing: explicit and typed members are stored separately, the parse step runs the real engine parser against synthesized context XML and cross-checks the round trip, and negative controls fail as expected.
- Made the alpha-check summary deterministic (no wall-clock timestamp or durations).
- Completed the dimensions spec grid: `SCN-XK-DIM-005` to `017` are now in the sidecar grid, ledger and feature tags are aligned (`SEC-INLINE-002`, streaming, export, cockpit), and the feature-grid golden is regenerated.
- Prefixed the remaining publishable crates (`xbrlkit-receipt-types`, `xbrlkit-ixhtml-scan`, `xbrlkit-edgar-identity`, `xbrlkit-calc11`, `xbrlkit-corpus-fs`, `xbrlkit-archive-zip`), inherited `repository`/`rust-version`/`authors` across crates, and fixed the workspace-only `xbrlkit-scenario-contract` README.
- Removed ten unused placeholder crates (`archive-zip`, `calc11`, `oracle-compare`, `sec-http`, `taxonomy-cache`, `taxonomy-package`, `xbrl-dimensions`, `xbrl-linkbases`, `xbrl-units`, `render-md`) and the CLI's `render-md` edge; the workspace is 39 members with 31 publishable crates. (`xbrlkit-archive-zip` and `xbrlkit-calc11` v0.1.0-alpha.2 were published to crates.io before the removal landed and remain there orphaned; nothing further will publish under removed names.)
- Added `cargo xtask package-check` and CI coverage to keep publishable crates packaging cleanly for crates.io.
- Switched internal workspace dependencies to inherited workspace entries so packaged manifests carry registry-compatible versions.
- Renamed the library facade `xbrlkit-core` to `xbrlkit-rs` (public library name `xbrlkit_rs`); the `crates/xbrlkit-core` directory is unchanged and the workspace dependency key follows the new package name.
- Made the CLI publishable: the `sec/efm-77/opco` profile pack ships inside the `xbrlkit-cli` package and is embedded as a fallback, so an installed binary works outside a workspace checkout (workspace checkouts keep using `profiles/` directly; a drift test keeps the snapshot in sync).
- Marked workspace-only tooling crates and test harnesses as `publish = false`; every production microcrate (including the CLI and facade) is publishable with no unpublished workspace dependencies in its closure.
- Added `cargo xtask publish-plan` (leaf-first crates.io publication order from the real dependency graph) and namespace/closure gates to `cargo xtask package-check`: every publishable crate must carry the `xbrlkit-` prefix.

## 0.1.0-alpha.1 - 2026-03-17

Initial public alpha of `xbrlkit`.

What works in this alpha:

- Profile-pack loading from disk for `sec/efm-77/opco`
- `xbrlkit-cli describe-profile --profile ... --json`
- `xbrlkit-cli validate-fixture --profile ... [--json]`
- Active SEC validation slices for `AC-XK-SEC-INLINE-001`, `AC-XK-TAXONOMY-001`, `AC-XK-TAXONOMY-002`, `AC-XK-DUPLICATES-001`, `AC-XK-IXDS-001`, and `AC-XK-IXDS-002`
- Shared scenario execution used by `cargo xtask test-ac`, `cargo xtask bdd --tags @alpha-active`, and `cargo xtask alpha-check`
- Checked-in schemas and goldens for the current alpha outputs

What is still intentionally limited:

- Filing manifest derivation from raw submissions
- Required-facts enforcement beyond the current active slices
- Broad EDGAR ingestion
- Broad XBRL processor coverage
- Oracle and differential lanes
- Wider BDD coverage outside the active alpha slices

Contribution policy for this alpha:

- License: `AGPL-3.0-or-later`
- External contributions require signing the repository CLA
