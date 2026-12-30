# xbrlkit-cli

## 0.1.0-alpha.5

With Rust 1.100.1, install the candidate into a dedicated root once the
cohort is available in your registry. The executable is named `xbrlkit-cli`
in both releases. Calling the absolute path selects the intended version.

```sh
cargo +1.100.1 install xbrlkit-cli --locked --version '=0.1.0-alpha.5' --root "$HOME/.xbrlkit/0.1.0-alpha.5"
"$HOME/.xbrlkit/0.1.0-alpha.5/bin/xbrlkit-cli" --version
```

See the [upgrade guide](https://github.com/EffortlessMetrics/xbrlkit/blob/ab80aa924e1947e23b8b08e4f192a79789302bf9/docs/how-to/alpha5-migration.md) for the
source install and saved-profile changes.

## Published alpha.4

Install the published CLI with Rust 1.100.1.

```sh
cargo +1.100.1 install xbrlkit-cli --locked --version '=0.1.0-alpha.4' --root "$HOME/.xbrlkit/0.1.0-alpha.4"
"$HOME/.xbrlkit/0.1.0-alpha.4/bin/xbrlkit-cli" describe-profile --profile sec/efm-77/opco --json
```

By default the CLI uses its embedded `sec/efm-77/opco` snapshot, even inside
a checkout. Use `--profile-root DIR` to load `DIR/profiles/<id>/` instead.
An invalid override fails without fallback. Other profile IDs require this flag.

The [alpha.4 quickstart](https://github.com/EffortlessMetrics/xbrlkit/blob/ab80aa924e1947e23b8b08e4f192a79789302bf9/README.md) validates two HTML fixtures and
inspects a local taxonomy. Taxonomy inspection is offline unless you pass
`--allow-network`. The [unreleased alpha.5 commands](https://github.com/EffortlessMetrics/xbrlkit/blob/ab80aa924e1947e23b8b08e4f192a79789302bf9/docs/STATUS.md)
include `inspect-submission` and `validate-filing`.
