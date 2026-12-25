# xbrlkit-taxonomy-loader

XBRL taxonomy loading from XSD and linkbase files.

## Usage

```toml
[dependencies]
xbrlkit-taxonomy-loader = "=0.1.0-alpha.5"
```

This loads local files and documents already in the loader's cache. To fetch
`http` and `https` taxonomies, enable the `http` feature:

```toml
xbrlkit-taxonomy-loader = { version = "=0.1.0-alpha.5", features = ["http"] }
```

Loading blocks the calling thread. In async code, run it inside
`tokio::task::spawn_blocking` or an equivalent.

See [xbrlkit](https://github.com/EffortlessMetrics/xbrlkit) for more.
