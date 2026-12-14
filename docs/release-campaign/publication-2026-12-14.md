# alpha.3 publication record

Campaign: #499. Issues: #506, #508.

This records the **actual publication** of the `0.1.0-alpha.3` cohort from the
qualified source merged to `main` as `2237ef9` (merge of #133). The preceding
qualification record is `docs/release-campaign/qualification-2026-12-14.md`.

## Result

All 11 public packages are published on crates.io at `0.1.0-alpha.3`, owned by
`EffortlessSteven`. Each archive was downloaded and its SHA-256 matched the
registry checksum:

| Package | SHA-256 of published archive |
| --- | --- |
| `xbrlkit-contexts` | `769ed182921d3384ac92e2f16e0989254ef3a1d29fdeae8ccf55e789ffa4f62a` |
| `xbrlkit-receipts` | `301f3ae342fce20a8b484a7c9d7868e077fd00e8f734eb86642430b5df673803` |
| `xbrlkit-report-types` | `08dc6213991aea03ed2944a87c9f23a6c3dd292afd3f9d980aaca179ff711a00` |
| `xbrlkit-stream` | `2524a03401e3de8352385b5cadade8133e33fbb93120c737cc8d4a8ad434d513` |
| `xbrlkit-taxonomy-types` | `dd7707239073bd19e357a1f3fbc61ac810e756793e7793a4cc67283d43ff1403` |
| `xbrlkit-inline` | `f35f8d2fb1c08644a6a6417af096dfc538bceb5fe53c5be7d42f8fc97e9b7cb0` |
| `xbrlkit-profiles` | `00bebfedca994ab1b2b219cb947544cbff0c687b890757fe75ae504fd54a7a5c` |
| `xbrlkit-taxonomy-loader` | `ca137119af138ed96b1cebe61bed692acec4214b2adae5564ab30983c300ee5c` |
| `xbrlkit-validation` | `5347352291dd15afd41249704ce6f07e7055ffdacb0b7d655e1d3578ae990fe8` |
| `xbrlkit-rs` | `44800bd047ce60150a1b847a21993124989ad48d8cfd4bf5f7449a1a80f39fe7` |
| `xbrlkit-cli` | `9d935b9d66d0bfa3509ee4e25cfa49d20223deb1a0846eaa98b248b27b305e74` |

The earlier alpha.2 helpers are untouched historical records:
`xbrlkit-archive-zip`, `xbrlkit-calc11`, `xbrlkit-conform`,
`xbrlkit-corpus-fs`, `xbrlkit-edgar-identity` (one version each, alpha.2).

## Publication run

`cargo +1.100.1 publish --workspace --locked --registry crates-io` from `main`
at `2237ef9`. crates.io accepts only a few new crate names per period, so the
run was interrupted by `429 Too Many Requests` after five uploads. Per the
procedure, publication resumed with explicit per-package publishes:

- first five: `contexts`, `receipts`, `report-types`, `stream`,
  `taxonomy-types`;
- then `inline`, `profiles`, `taxonomy-loader`, `validation`, `rs`, each after
  the retry timestamp in the rate-limit response;
- finally `cli`.

No package was uploaded twice. The remaining-set dry-run
(`--workspace --exclude <published> --dry-run`) passed before resuming.

## Registry-only consumers

- **Facade**: a crate with no path dependencies and only
  `xbrlkit-rs = "0.1.0-alpha.3"` builds a `ContextSet` and
  `DimensionTaxonomy`, runs context completeness and dimension validation
  (unknown-member negative control included), exports and diffs reports.
- **CLI**: `cargo install xbrlkit-cli --version 0.1.0-alpha.3` installs the
  registry archive; from a directory outside the repository
  `describe-profile` prints the packaged `sec/efm-77/opco` pack,
  `validate-fixture --json` validates an external fixture, and
  `inspect-taxonomy https://…` fails with
  `network access disabled by the offline policy`.

## Remaining actions (separate authorization)

1. Authorized release tag (`v0.1.0-alpha.3`) and release record on the
   qualified source; the release workflow's tag guard compares the tag with the
   workspace version.
2. Dispositions for the 105 still-open PRs per
   `docs/release-campaign/pr-disposition-ledger.md`; no PR was closed by this
   campaign.
