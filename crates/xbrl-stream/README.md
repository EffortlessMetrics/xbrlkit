# xbrlkit-stream

Streaming reader for plain XBRL instances. See the [parser limits](https://github.com/EffortlessMetrics/xbrlkit/blob/ab80aa924e1947e23b8b08e4f192a79789302bf9/docs/STATUS.md).

## 0.1.0-alpha.5 dependency

Use this exact version when it is available in your registry.

```toml
[dependencies]
xbrlkit-stream = "=0.1.0-alpha.5"
```

## Published alpha.4 dependency

This pin covers only `xbrlkit-stream`. If you use other XBRLKit crates,
restore your application's known-good `Cargo.lock`. Verify an all-alpha.4
XBRLKit graph with `cargo tree --locked` and build with `cargo build --locked`.
See [staying on alpha.4](https://github.com/EffortlessMetrics/xbrlkit/blob/ab80aa924e1947e23b8b08e4f192a79789302bf9/docs/how-to/alpha5-migration.md#staying-on-alpha4).

```toml
[dependencies]
xbrlkit-stream = "=0.1.0-alpha.4"
```

See [xbrlkit](https://github.com/EffortlessMetrics/xbrlkit) for more.
