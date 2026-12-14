# alpha.4 publication record (2026-12-14)

Published source: `main` at `45dee33` (merge of #517, Rust 1.100.1). alpha.3 remains published at `2237ef9`; the five alpha.2 helpers remain historical.

## Result

All 11 public packages are published on crates.io at `0.1.0-alpha.4`, owned by `EffortlessSteven`. Every downloaded archive matched the registry SHA-256 and its `.cargo_vcs_info.json` records commit `45dee33`.

| Package | SHA-256 of published archive |
| --- | --- |
| `xbrlkit-contexts` | `0daa7fa70748578fa51acb3fed33378d3da4fe4cf181f968ff837b29e6a2c6a2` |
| `xbrlkit-receipts` | `7c9863cf2b3ab02ca0c2dd839096cd438a82bdac507fbd9d2f3562547f41e62a` |
| `xbrlkit-report-types` | `36fa6d210440ff5bf6af1dd3a52e254ba0a1c7fadce0df61d73936cae5c8f0e7` |
| `xbrlkit-stream` | `6a62ab774f0bbeb1591353c91994c251f905ab6d83277d4b889ca7b3ae7bc5a1` |
| `xbrlkit-taxonomy-types` | `b11c193aedc536a745f236c5369d3d30d15c48361b702b762d7d730bb184a737` |
| `xbrlkit-inline` | `5e77063d05de9d230b37c38a077c37e79842e0e45212b44ed6b8bbac34164424` |
| `xbrlkit-profiles` | `06c19a30c25af10cc831da607e64a79d14e70ca27f875b3404c116c9025e4800` |
| `xbrlkit-taxonomy-loader` | `b2040d17351693400993c2b57936051b1695d55b98a91b02b97c67afebb2f717` |
| `xbrlkit-validation` | `13a1c0a86db0db4fa50dc61d3e4939dcd925420ccdbacd0ccd1a2d379711841b` |
| `xbrlkit-rs` | `ef2da0adeda55d75bffe5d6fe27a0e865e09cbd0af26dc9bee7f12511c57aaa5` |
| `xbrlkit-cli` | `861d7105ebac42910dc82685a6670553315064026fa87c751bf8249878494d65` |

## Publication run

Native `cargo +1.100.1 publish --workspace --locked --registry crates-io` from the clean `45dee33` tree. Single-package `-p` publishing cannot resolve unpublished `0.1.0-alpha.4` siblings, so the documented native workspace mechanism was used; all eleven uploaded in one pass without rate-limit interruption.

## Registry consumers

- Facade: a fresh crate depending only on `xbrlkit-rs = "0.1.0-alpha.4"` builds contexts/taxonomy, validates (with the unknown-member negative control), exports via `export_json`/`export_json_to` and diffs reports.
- CLI: `cargo install xbrlkit-cli --version 0.1.0-alpha.4 --locked` from outside the checkout; `describe-profile` and `validate-fixture --json` work and `inspect-taxonomy https://…` refuses with the offline policy error.
- Installed-from-path CLI on the same source (`45dee33`) passed the same checks before upload.

## Release identity

Tag `v0.1.0-alpha.4` and GitHub Release identify `45dee33`; release notes list supported behavior, API changes (canonical expanded names, fallible export) and limitations.