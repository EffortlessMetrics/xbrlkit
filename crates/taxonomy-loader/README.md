# xbrlkit-taxonomy-loader

XBRL taxonomy loading from XSD and linkbase files.

## 0.2.0-alpha.5 usage

Use this exact version when it is available in your registry.

```toml
[dependencies]
xbrlkit-taxonomy-loader = "=0.2.0-alpha.5"
```

This loads local files and documents already in the loader's cache. To fetch
`http` and `https` taxonomies, enable the `http` feature:

```toml
xbrlkit-taxonomy-loader = { version = "=0.2.0-alpha.5", features = ["http"] }
```

Loading blocks the calling thread. In async code, run it inside
`tokio::task::spawn_blocking` or an equivalent.

## Discovery limits

One load follows at most 128 schemas in an import chain and schedules at
most 1,024 distinct requests, including the entrypoint. An include under
a different namespace or a reference to a different embedded linkbase ID
can require a separate view of the same document. The loader fetches that
document once and charges each parsed view against a 256 MiB total XML
budget. Cached documents count too. Each HTTP response is limited to 10 MiB.

A shared locator label can expand one arc into many relationships. The
loader allows up to 1,000,000 dimensional relationships and charges up to
256 MiB for their expanded data, including endpoints and arc attributes.
Equivalent arcs also count. The budget measures the data expanded before
deduplication. Process memory also includes XML trees and allocator overhead.
Exceeding a limit fails the load without returning a partial taxonomy.

See [xbrlkit](https://github.com/EffortlessMetrics/xbrlkit) for more.
