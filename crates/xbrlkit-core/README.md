# xbrlkit-rs

Core XBRL processing and validation (library facade).

## Usage

```toml
[dependencies]
xbrlkit-rs = "0.1.0-alpha.5"
```

The facade alone validates a filing: `load_packaged_profile("sec/efm-77/opco")`
returns the SEC profile that ships with the library, and `TaxonomyLoader` reads
the taxonomy. The filer's own schema files must be written to disk first, and
the standard taxonomies come from a cache directory that you supply; the `http`
feature, off by default, allows downloading them. The crate documentation has a
complete example.

`export_json` writes the internal report, not xBRL-JSON or another OIM format.
Its facts refer to context and unit ids that the output does not define.

See [xbrlkit](https://github.com/EffortlessMetrics/xbrlkit) for more.