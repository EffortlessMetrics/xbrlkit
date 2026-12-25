# xbrlkit-cli

Command-line interface for the xbrlkit XBRL toolkit.

## Installation

```bash
cargo install xbrlkit-cli --version 0.1.0-alpha.2
```

The `sec/efm-77/opco` profile pack is compiled into the binary, so an
installed binary works without a workspace checkout. The installed binary
always uses its packaged snapshot (fixed at compile time), even when
invoked inside a checkout. Other profile packs
resolve from a workspace checkout as before.

## Usage

```bash
xbrlkit-cli --help
```

See [xbrlkit](https://github.com/EffortlessMetrics/xbrlkit) for more.
