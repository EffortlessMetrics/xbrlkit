# xbrlkit-report-types

XBRL report data types and structures.

## 0.2.0-alpha.5 dependency

Use this exact version when it is available in your registry.

```toml
[dependencies]
xbrlkit-report-types = "=0.2.0-alpha.5"
```

The new `Fact` fields carry nil state and language. A typed round trip through
alpha.4 loses those fields. Forward the original JSON bytes when preservation
is required.

## Published alpha.4 dependency

```toml
[dependencies]
xbrlkit-report-types = "=0.1.0-alpha.4"
```

See [xbrlkit](https://github.com/EffortlessMetrics/xbrlkit) for more.
