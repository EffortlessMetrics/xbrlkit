# Moving from 0.1.0-alpha.4 to 0.2.0-alpha.5

Choose the release deliberately. The new numeric line keeps the prerelease
ranges published with alpha.4 from selecting the changed types. All eleven
new packages request their siblings at exactly `=0.2.0-alpha.5`. Existing
alpha.4 applications can keep their release and lockfile.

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
cargo +1.100.1 install --locked --path crates/xbrlkit-cli --root "$HOME/.xbrlkit/0.2.0-alpha.5-source"
"$HOME/.xbrlkit/0.2.0-alpha.5-source/bin/xbrlkit-cli" --version
```

Once all eleven packages are available in your registry, install in a
fresh, empty directory separate from the source build. Both builds print
the same version. Confirm the package source in Cargo’s installation
record before relying on the registry result.

```sh
cargo +1.100.1 install xbrlkit-cli --locked --version '=0.2.0-alpha.5' --root "$HOME/.xbrlkit/0.2.0-alpha.5"
```

Verify the registry executable, then run a pinned filing from the repository
root. For a source build, use the directory ending in `-source` for both commands.

```sh
"$HOME/.xbrlkit/0.2.0-alpha.5/bin/xbrlkit-cli" --version
"$HOME/.xbrlkit/0.2.0-alpha.5/bin/xbrlkit-cli" validate-filing \
  corpus/sec/aapl-10-k-2026/0000320193-26-000026.txt \
  --taxonomy-cache corpus/sec/aapl-10-k-2026/taxonomy-cache \
  --profile sec/efm-77/opco --json
```

Expect `xbrlkit-cli 0.2.0-alpha.5` and an exit status of 0 for the sample.
The corpus lives in the checkout. No network access is needed for this
filing. The new version flag is absent from the alpha.4 executable.

## Rust

After publication, set the facade dependency in the consuming project.
Use the same exact version for any direct dependencies on its sibling
crates. Review `cargo tree` and commit the resulting application lockfile.

```toml
[dependencies]
xbrlkit-rs = "=0.2.0-alpha.5"
```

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
