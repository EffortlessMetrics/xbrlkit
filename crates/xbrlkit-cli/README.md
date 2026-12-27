# xbrlkit-cli

Install the published CLI with Rust 1.100.1.

```sh
cargo +1.100.1 install xbrlkit-cli --version 0.1.0-alpha.4 --locked
xbrlkit-cli describe-profile --profile sec/efm-77/opco --json
```

By default the CLI uses its embedded `sec/efm-77/opco` snapshot, even inside
a checkout. Use `--profile-root DIR` to load `DIR/profiles/<id>/` instead.
An invalid override fails without fallback. Other profile IDs require this flag.

The [alpha.4 quickstart](../../README.md) validates two HTML fixtures and
inspects a local taxonomy. Taxonomy inspection is offline unless you pass
`--allow-network`. The [unreleased alpha.5 commands](../../docs/STATUS.md)
include `inspect-submission` and `validate-filing`.
