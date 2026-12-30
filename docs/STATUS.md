# Support and acceptance evidence

## Published 0.1.0-alpha.4

Start with the [installed CLI and external Rust example](../README.md).
The [publication record](release-campaign/publication-2026-12-14-alpha4.md)
ties the registry archives and consumer checks to `45dee33` on Rust 1.100.1.
The [package map](reference/repo-map.md) lists public imports and retired names.
These results apply to an all-alpha.4 graph. A fresh or updated alpha.4
application may select incompatible alpha.5 siblings. See the
[lockfile and migration guidance](how-to/alpha5-migration.md).

| Operation | What the release checks | Evidence at the release tag |
| --- | --- | --- |
| `describe-profile` | The CLI embeds `sec/efm-77/opco`. An explicit `--profile-root DIR` selects `DIR/profiles/<id>/` with no fallback. Other IDs need an explicit root. | [CLI selection and snapshot tests][profile] |
| `validate-fixture` / `validate_html_members` | Assemble named HTML members, flag restricted inline markup, check required concept names, prohibited negatives and duplicates. The scanner looks for literal `ix:` markup. It cannot validate arbitrary XHTML or a raw SEC submission. | [One and two members][ixds], [required facts][required], [scanner][scan], [restrictions][efm], [numeric checks][numeric], [duplicates][duplicates] |
| `inspect-contexts` / `validate_contexts` | Read context identifiers, periods and dimensional members. For dimensional checks, pass facts, a context set and a dimension taxonomy to `validate_dimensions`. Use expanded `{uri}local` keys for resolved dimensions and members. | [Context parser tests][contexts], [member and namespace controls][dimensions] |
| `inspect-taxonomy` | Load local schemas and linked definitions. The CLI builds in HTTP support but requires `--allow-network` to fetch a URL. | [Loader scenarios][tax], [offline, transport and cache tests][loader] |
| `xbrlkit-stream` | Incrementally read plain XBRL instances and deliver facts, contexts and units to a handler. The tests exercise bounded reads, without establishing a peak memory limit or full XML/XBRL coverage. | [Streaming scenarios][stream], [reader tests][reader] |
| Export and comparison | `to_json_value` projects members, facts and findings. Handle the `Result` from `export_json` and `export_json_to`, including write and flush errors. `diff_reports` compares sets of strings built from concept, context reference and value. It ignores multiplicity, units, decimals and findings. | [Projection][projection], [writer failure tests][export], [comparison key][diff], [registry consumer](release-campaign/publication-2026-12-14-alpha4.md#registry-consumers) |

The [alpha.4 facade][facade] re-exports report, receipt, profile, context,
dimension and DTS types. Supply profile data with `load_profile_from_workspace`
or `load_profile_from_strs`. A default `ProfilePack` has no configured SEC
rules. The [loader package][features] is separate. Its default build supports
local files and configured cache hits. Enable its `http` feature to fetch
uncached URLs with `TaxonomyLoader::new()`. `TaxonomyLoader::offline()`
refuses network access even when HTTP support is compiled in.

The [private EDGAR scaffold][edgar] synthesizes identity and attachment data.
The release provides no public submission importer or filing verdict.

[profile]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/xbrlkit-cli/src/main.rs
[ixds]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/specs/features/inline/ixds_assembly.feature
[required]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/specs/features/sec/required_facts.feature
[scan]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/ixhtml-scan/src/lib.rs
[efm]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/validation-run/src/efm.rs
[numeric]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/validation-run/src/numeric/mod.rs
[duplicates]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/specs/features/foundation/duplicate_facts.feature
[contexts]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/xbrl-contexts/src/lib.rs
[dimensions]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/validation-run/src/dimensional/tests.rs
[tax]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/specs/features/taxonomy/taxonomy_loader.feature
[loader]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/taxonomy-loader/src/lib.rs
[stream]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/specs/features/performance/streaming_parser.feature
[reader]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/xbrl-stream/src/lib.rs
[projection]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/xbrlkit-core/src/oim.rs
[export]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/xbrlkit-core/src/export.rs
[diff]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/xbrlkit-core/src/diff.rs
[facade]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/xbrlkit-core/src/lib.rs
[features]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/taxonomy-loader/Cargo.toml
[edgar]: https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/edgar-identity/src/lib.rs

## Unreleased 0.1.0-alpha.5 source

- **Submission manifest.** `inspect-submission` and `load_from_submission`
  read SEC headers and document blocks and retain co-registrants. A count
  shortfall warns only when the submission has a final closing marker.
  Extra documents and unterminated shortfalls fail. See the
  [manifest scenarios](../specs/features/foundation/filing_manifest.feature)
  and [importer tests](../crates/xbrlkit-core/src/edgar.rs) from
  [#525](https://github.com/EffortlessMetrics/xbrlkit/pull/525).
- **Filing validation.** `validate-filing` checks one inline primary document.
  It rejects submissions with no inline primary or with shared inline data
  in another document. A separate inline filing fee exhibit gets a warning
  and stays unchecked, as the
  [assembly tests](../crates/xbrlkit-core/src/submission.rs) show. Provide
  `--taxonomy-cache DIR` for the referenced taxonomies. A missing cache or
  unresolved input taxonomy produces an error finding. Fetching missing
  documents requires `--allow-network`. The [CLI contract tests](../crates/xbrlkit-cli/tests/cli_contract.rs)
  distinguish a completed run without errors (0), an error verdict (1)
  and no usable result (2).
- **Scope of the evidence.** The [offline acceptance tests](../crates/xbrlkit-cli/tests/filing_acceptance.rs)
  check the [Apple 10-K](../corpus/manifests/sec-aapl-10-k-2026.yaml)
  introduced in [#524](https://github.com/EffortlessMetrics/xbrlkit/pull/524)
  and [Boot Barn 10-K](../corpus/manifests/sec-boot-barn-10-k-2026.yaml),
  including representative facts, findings and receipts. Read the warnings
  even on exit 0. These cases do not establish general EDGAR ingestion,
  multi-document inline validation, all transforms, complete dimensional or
  EFM conformance, or parity with another processor.
- **Library.** The [source facade test](../crates/xbrlkit-core/tests/facade.rs)
  exercises `assemble_submission`, `load_packaged_profile`, `TaxonomyLoader`
  and `validate_filing`. The [facade’s optional HTTP feature](../crates/xbrlkit-core/Cargo.toml)
  forwards to the loader. [Report comparison](../crates/xbrlkit-core/src/diff.rs)
  also considers unit ID, decimals, language and nil state. In both versions,
  JSON is an internal report projection. It lacks the context and unit
  definitions needed for an OIM exchange document.

## Filing limits in 0.1.0-alpha.5

The v77 operating-company profile checks required names against configured
namespaces. The [profile migration](../crates/sec-profile-types/MIGRATION.md)
and [filing rules](../crates/validation-run/README.md) explain which values,
contexts and header fields supply evidence. There is no bundled v78 profile.

With a usable header, the embedded profile requires 14 names on 10-K,
10 on 10-Q and nine on ordinary 8-K filings. Current fiscal year end stays
required for 10-Q. The annual indicator and auditor names no longer apply
to those quarterly or current reports. Item 5.03, the separate quarterly
indicator and full form-specific filing rules remain unchecked. Negative
count checks use the local concept name. Signed movements in accounts
receivable and payable are allowed. The name heuristic cannot determine
all taxonomy sign constraints.

Two additional complete Apple submissions were checked outside the
synthetic suite with the existing 2025 taxonomy cache. The [10-Q](https://www.sec.gov/Archives/edgar/data/320193/000032019326000013/0000320193-26-000013.txt)
contained 845 facts and the [8-K](https://www.sec.gov/Archives/edgar/data/320193/000032019326000011/0000320193-26-000011.txt)
contained 40. Neither had an error finding. The 10-Q had one informational
duplicate finding. Changing only the DEI DocumentType to the same local name
in the issuer namespace gave exit 1 and `SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE`
on each submission. The [receipts and SHA-256 pins](release-campaign/alpha5-forms.json)
cover both complete submissions and those two edits. The
[offline replay](../plans/alpha5-readiness.md#quarterly-and-current-report-replay)
exercises an installed CLI. Comparing facts with the XML instances in the
same submissions checks extraction. It does not establish agreement with
SEC validation decisions.

On 123 selected cases with recorded SEC results, the integrated source agreed
on whether an ordinary error was present in 105 cases. Fourteen SEC-only
differences persisted, including two extra Apple facts in a disallowed
dimensional context. Four additional cases were stricter locally. A nil current
fact failed locally even when a prior duration had a usable value.
These are targeted regression cases, not a population error rate.

Axis membership does not establish whether a primary item may use that axis.
Role-aware closed-hypercube applicability remains unchecked. Cache hits and a
taxonomy digest cannot prove that a schema was imported from a permitted
location or that every combination of versions is allowed. In particular,
a reference dated 2099 backed by cached 2026 bytes and mixed DEI 2025 and
2026 imports with US GAAP 2026 need independent checks.

All 147 escaped values on the two pinned filings matched the reference.
Eleven of 112 additional escaping controls still differed. The SEC transform
namespace uses HTTP. Support for its HTTPS spelling is a Rust extension.
An exit status of 0 does not imply SEC acceptance.

Escaped XHTML with relative links needs an absolute HTML base or an
explicit HTTP(S) member address. A local path or submission member name
alone supplies neither. The CLI reports `XBRL.INLINE.ESCAPE` and clears
the affected value when it cannot resolve the link. Keep the original
submission for inspection. Never interpret a failed extraction as an
assertion that the filer provided empty text.

For duplicate checks, unresolved typed QName values stay separate by
context ID because the flattened context lacks their namespace bindings.
This can miss equivalent declarations. Exact string values remain
comparable when the taxonomy declares a string domain.

For remaining release work, see the [alpha.5 plan](../plans/alpha5-readiness.md).
For current scenario selection, use the [compiled grid](../tests/goldens/feature.grid.v1.json)
and [alpha gate](../xtask/src/alpha_check.rs). The gate dispatches
`execution: direct` to `test-ac` and `execution: bdd` to the BDD runner.
