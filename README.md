# xbrlkit

[![CI](https://github.com/EffortlessMetrics/xbrlkit/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/EffortlessMetrics/xbrlkit/actions/workflows/ci.yml)
[![Coverage](https://github.com/EffortlessMetrics/xbrlkit/actions/workflows/coverage.yml/badge.svg?branch=main)](https://github.com/EffortlessMetrics/xbrlkit/actions/workflows/coverage.yml)
[![Codecov](https://codecov.io/gh/EffortlessMetrics/xbrlkit/branch/main/graph/badge.svg)](https://codecov.io/gh/EffortlessMetrics/xbrlkit)
[![MSRV](https://img.shields.io/badge/MSRV-1.100.1-blue.svg)](Cargo.toml)
[![License](https://img.shields.io/badge/license-AGPL--3.0--or--later-blue.svg)](LICENSE)

xbrlkit is an alpha Rust toolkit for reading and checking XBRL and inline XBRL,
with an initial focus on SEC operating-company filings. It checks selected rules.
A successful run does not establish full XBRL, dimensional or EFM conformance.

Use **Rust 1.100.1** (the [minimum and pinned toolchain](rust-toolchain.toml)).
The [published packages](docs/release-campaign/publication-2026-12-14-alpha4.md)
are **0.1.0-alpha.4**. This checkout develops **0.1.0-alpha.5**.
See the [package and import migration map](docs/reference/repo-map.md) and
[support limits and acceptance tests](docs/STATUS.md).

**Alpha releases can break compatibility.** Pinning only the alpha.4 facade
allows Cargo to select newer siblings on a fresh resolve or update. Keep
a verified alpha.4 lockfile and build with `--locked`, or upgrade together.
The [upgrade guide](docs/how-to/alpha5-migration.md) covers exact dependency
pins, separate CLI installation roots, SEC profile migration and the report
fields lost by a typed round trip through alpha.4.

## Install the alpha.4 CLI

With Rust 1.100.1 installed through rustup and Cargo’s bin directory on your
PATH, run these commands from any directory. If you already use another
version, follow the [separate-root instructions](docs/how-to/alpha5-migration.md#cli)
to keep both executables.

```sh
cargo +1.100.1 install xbrlkit-cli --version '=0.1.0-alpha.4' --locked
xbrlkit-cli describe-profile --profile sec/efm-77/opco --json
```

The binary embeds this profile. An explicit `--profile-root DIR` takes precedence
and reads `DIR/profiles/<profile-id>/`. A missing or invalid override fails.
Without the flag, the CLI never searches a checkout for this or another profile.

For the following example, use the root of the
[alpha.4 source tree](https://github.com/EffortlessMetrics/xbrlkit/tree/v0.1.0-alpha.4)
or copy its [fixtures](https://github.com/EffortlessMetrics/xbrlkit/tree/v0.1.0-alpha.4/fixtures/synthetic)
with the same directory structure. The CLI installation does not include them.

```sh
xbrlkit-cli validate-fixture --profile sec/efm-77/opco --json \
  fixtures/synthetic/inline/ixds-two-file-01/member-a.html \
  fixtures/synthetic/inline/ixds-two-file-01/member-b.html
xbrlkit-cli inspect-taxonomy --json fixtures/synthetic/taxonomy/standard-location-01/schema.xsd
```

Expect two members, 14 facts, no findings and exit 0 from validation. Omit
`member-b.html` and the missing registrant name and central index key give
exit 1. Taxonomy inspection reads the local schema and linked files offline.
Only `inspect-taxonomy --allow-network` permits remote fetching.

## Use the alpha.4 Rust facade

Use this example only with an existing application that already depends on
`xbrlkit-rs` at `=0.1.0-alpha.4` and has a known-good all-alpha.4
`Cargo.lock`. **Do not generate a fresh lockfile from the facade pin alone.**
Run `cargo +1.100.1 tree --locked` in the application and check that every
XBRLKit entry is `0.1.0-alpha.4`. If the check fails, restore the verified
lockfile before continuing.

Without that lockfile, follow the [guide to pinning all nine alpha.4
packages](docs/how-to/alpha5-migration.md#staying-on-alpha4) in a separate
application. For a new alpha.5 project, wait until the full set is available
and use the [alpha.5 Rust instructions](docs/how-to/alpha5-migration.md#rust).

Save this as `src/main.rs` in a copy of the verified application and run
`cargo +1.100.1 run --locked`. Its one-rule profile needs no external files.

```rust
use xbrlkit_rs::{ProfilePack, RunResult, diff_reports, export_json, validate_html_members};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let profile = ProfilePack {
        required_facts: vec!["dei:DocumentType".into()],
        ..ProfilePack::default()
    };
    let html = r#"<ix:nonNumeric name="dei:DocumentType" contextRef="c1">10-K</ix:nonNumeric>"#;
    let run = validate_html_members(&[("cover.html", html)], &profile);
    assert_eq!(run.receipt.result, RunResult::Success);
    assert_eq!(run.report.facts[0].value, "10-K");

    let missing = validate_html_members(&[("cover.html", "<html></html>")], &profile);
    assert_eq!(missing.receipt.result, RunResult::Error);
    let (changes, _) = diff_reports(&missing.report, &run.report);
    assert_eq!(changes.len(), 1);

    let (json, _) = export_json(&run.report)?;
    println!("{json}");
    Ok(())
}
```

For your own profile files, use `load_profile_from_workspace` or
`load_profile_from_strs`. Only the alpha.4 CLI embeds the SEC pack.
Use the separate `xbrlkit-taxonomy-loader` package for taxonomy I/O.
Its `http` feature is off by default. The [alpha.4 facade exports](https://github.com/EffortlessMetrics/xbrlkit/blob/v0.1.0-alpha.4/crates/xbrlkit-core/src/lib.rs)
include context and taxonomy types. JSON exports contain the internal report
with unresolved context and unit IDs.

## Work from source (unreleased alpha.5)

From this checkout, run the candidate without replacing an installed CLI.

```sh
cargo +1.100.1 run --locked -p xbrlkit-cli -- --version
cargo +1.100.1 run --locked -p xbrlkit-cli -- validate-filing \
  corpus/sec/aapl-10-k-2026/0000320193-26-000026.txt \
  --taxonomy-cache corpus/sec/aapl-10-k-2026/taxonomy-cache \
  --profile sec/efm-77/opco --json
```

Check for `xbrlkit-cli 0.1.0-alpha.5` and a completed filing receipt.
Exit 0 covers only the [implemented checks](docs/STATUS.md).

The [source example](crates/xbrlkit-core/src/lib.rs) uses the new submission
and filing APIs, `load_packaged_profile` and the re-exported `TaxonomyLoader`.
The source CLI adds `inspect-submission` and `validate-filing` for filings
with one inline primary document. See the [alpha.5 plan](plans/alpha5-readiness.md)
for outstanding work.

Use the [scenario ledger](specs/spec_ledger.yaml), [features and sidecars](specs/features)
and [maintainer commands](docs/how-to/maintainer-commands.md) for source checks.
`cargo xtask alpha-check` runs the active direct and BDD scenarios.
[Coverage](docs/ci/coverage.md) measures code execution only.

## Workspace layout

- [Profiles](profiles/) hold versioned SEC rules. [Contracts](contracts/) define the JSON schemas.
- [Fixtures](fixtures/) contain synthetic inputs. The [corpus](corpus/) holds pinned filings and taxonomy data.
- [Crates](crates/) implement the libraries and CLI. [xtask](xtask/) runs repository checks and writes receipts.

## License and contributions

`xbrlkit` is licensed under `AGPL-3.0-or-later`.

External contributions require signing the repository [CLA](./CLA.md). `xbrlkit`'s public alpha contribution policy is `AGPL-3.0-or-later` plus CLA, and accepted contributions remain under the same license.

Please do not use public issues for security-sensitive reports. See [SECURITY.md](./SECURITY.md).
