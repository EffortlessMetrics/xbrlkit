# xbrlkit-taxonomy-types

Represent XBRL dimensions, domains, members and hypercubes. Use
[`xbrlkit-taxonomy-loader`](https://crates.io/crates/xbrlkit-taxonomy-loader)
to read a taxonomy from schemas and linkbases.

## 0.1.0-alpha.5 usage

Use this exact version when it is available in your registry.

```toml
[dependencies]
xbrlkit-taxonomy-types = "=0.1.0-alpha.5"
```

An explicit axis can have multiple domains in different link roles.
`DimensionTaxonomy::domains_for_dimension` returns all their names in
lexical order. The first stays in the string-valued `dimension_domains`
map for readers of the alpha.4 format. Additional names appear in
`additional_dimension_domains` only when needed.

Call `validate_member` to check whether an explicit member can be reported
on an axis. It accounts for role-specific reachability and default members.
It does not determine which hypercubes apply to a fact.
