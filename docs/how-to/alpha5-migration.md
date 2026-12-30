# Moving from 0.1.0-alpha.4 to 0.1.0-alpha.5

**Upgrade the XBRLKit dependencies together.** Alpha releases may break
source and behavior compatibility. Each alpha.5 package requests its
siblings at exactly `=0.1.0-alpha.5`. Wait until the entire cohort is
available before upgrading. Use the [Rust](#rust), [CLI](#cli) and
[profile](#sec-profiles) steps below.

## Staying on alpha.4

The published alpha.4 manifests allow later prereleases on the same
numeric line. Even `xbrlkit-rs = "=0.1.0-alpha.4"` pins only the facade.
Fresh resolution or a full update can select alpha.5 siblings. These
mixed graphs are unsupported. They can fail to compile or change validation
results. [Issue #529](https://github.com/EffortlessMetrics/xbrlkit/issues/529)
records a case where present facts were reported missing. Exact pins in
the new packages cannot change the old requirements. No upload order
protects every old consumer.

Restore the application's known-good `Cargo.lock`, verify every XBRLKit
entry with `cargo +1.100.1 tree --locked` and use `--locked` for builds and
tests. A library's own lockfile does not constrain downstream applications.
For a fresh copy of the [alpha.4 facade example](../../README.md#use-the-alpha4-rust-facade)
without that lockfile, pin its entire XBRLKit graph in the application.

```toml
[dependencies]
xbrlkit-rs = "=0.1.0-alpha.4"
xbrlkit-contexts = "=0.1.0-alpha.4"
xbrlkit-inline = "=0.1.0-alpha.4"
xbrlkit-profiles = "=0.1.0-alpha.4"
xbrlkit-receipts = "=0.1.0-alpha.4"
xbrlkit-report-types = "=0.1.0-alpha.4"
xbrlkit-stream = "=0.1.0-alpha.4"
xbrlkit-taxonomy-types = "=0.1.0-alpha.4"
xbrlkit-validation = "=0.1.0-alpha.4"
```

Generate and verify the application lockfile. If you also use the separate
taxonomy loader, pin it to `=0.1.0-alpha.4` too. Remove any pins added only for
this example when migrating.

## CLI

Both releases install a binary named `xbrlkit-cli`. Use separate installation
roots and explicit executable paths. Installing into the same bin directory
can replace the other version.

Install the published release and inspect its packaged profile.

```sh
cargo +1.100.1 install xbrlkit-cli --locked --version '=0.1.0-alpha.4' --root "$HOME/.xbrlkit/0.1.0-alpha.4"
"$HOME/.xbrlkit/0.1.0-alpha.4/bin/xbrlkit-cli" describe-profile --profile sec/efm-77/opco --json
```

Before publication, install the candidate from the repository root.

```sh
cargo +1.100.1 install --locked --path crates/xbrlkit-cli --root "$HOME/.xbrlkit/0.1.0-alpha.5-source"
"$HOME/.xbrlkit/0.1.0-alpha.5-source/bin/xbrlkit-cli" --version
```

Once all eleven packages are available in your registry, install in a
fresh, empty directory separate from the source build. Both builds print
the same version. Confirm the package source in Cargo’s installation
record before relying on the registry result.

```sh
cargo +1.100.1 install xbrlkit-cli --locked --version '=0.1.0-alpha.5' --root "$HOME/.xbrlkit/0.1.0-alpha.5"
```

Verify the registry executable, then run a pinned filing from the repository
root. For a source build, use the directory ending in `-source` for both commands.

```sh
"$HOME/.xbrlkit/0.1.0-alpha.5/bin/xbrlkit-cli" --version
"$HOME/.xbrlkit/0.1.0-alpha.5/bin/xbrlkit-cli" validate-filing \
  corpus/sec/aapl-10-k-2026/0000320193-26-000026.txt \
  --taxonomy-cache corpus/sec/aapl-10-k-2026/taxonomy-cache \
  --profile sec/efm-77/opco --json
```

Expect `xbrlkit-cli 0.1.0-alpha.5` and an exit status of 0 for the sample.
The corpus lives in the checkout. No network access is needed for this
filing. The new version flag is absent from the alpha.4 executable.

## Rust

After publication, set the facade dependency in the consuming project.
Use the same exact version for any direct dependencies on its sibling
crates. Remove obsolete direct pins and update your code and profiles
before interpreting validation results.

```toml
[dependencies]
xbrlkit-rs = "=0.1.0-alpha.5"
```

Run `cargo +1.100.1 check` to resolve from the existing lockfile or start
fresh. Inspect `cargo +1.100.1 tree --locked` for a single XBRLKit version,
`0.1.0-alpha.5`. Run `cargo +1.100.1 test --locked` and commit the reviewed
application lockfile. Verify both a valid filing and a missing-fact control.

The [facade example](../../crates/xbrlkit-core/src/lib.rs) shows the new
submission and filing APIs. Update literals for `Fact` (`nil`, `language`),
`ProfilePack` (`required_fact_namespaces`, `required_fact_forms`) and
`RequiredFactsFile` (`required_fact_forms`). Preserve actual nil and language
information when creating a fact. Review [other public changes](../../CHANGELOG.md)
including the dimension model, error variants and report comparison.

A typed deserialization into alpha.4's report followed by serialization
**drops the new nil and language fields**. Reading that output back into
the new types defaults the missing fields to false and no language. An
empty string cannot recover the original nil state. Raw forwarding of
the original JSON bytes preserves both fields. For typed processing, use
the matching reader and writer. This JSON is an internal model with
unresolved references, not a general interchange format.

## SEC profiles

Use the embedded `sec/efm-77/opco` pack or [update a copy of the saved
profile](../../crates/sec-profile-types/MIGRATION.md). Keep the original
alpha.4 directory for older callers. The required DEI namespaces are
`http://xbrl.sec.gov/dei/2025` and `http://xbrl.sec.gov/dei/2026`.
A supported taxonomy year alone supplies no namespace binding.

Copy both the namespace bindings and the `required_fact_forms` mapping
from the migration guide. A namespace-only update retains the old uniform
policy and can report annual facts missing on a 10-Q or 8-K. The embedded
pack uses the submission header to select its requirements. Preserve the
original 14 names when migrating. A call without a form checks all 14.

An incompatible explicit profile root produces exit 2 with diagnostic
output on stderr. A borrowed, already-decoded pack can instead yield
`SEC.PROFILE.REQUIRED_FACT_NAMESPACES` during validation. Fix this before
interpreting the filing. Provide the parsed evidence, eligible contexts and
submission header when calling `validate_filing`. See the [supported
checks and known differences](../STATUS.md). The profile stays at v77.
