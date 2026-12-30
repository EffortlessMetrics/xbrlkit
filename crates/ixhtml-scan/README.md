# xbrlkit-inline

Inline XBRL (iXBRL) HTML scanning utilities.

For escaped XHTML, relative links require an explicit HTTP(S) document
address or an absolute HTML base. Local member names do not establish
an origin. Inspect `XBRL.INLINE.ESCAPE` errors before using extracted
values. Parsing never fetches a link. A member has a 16 MiB budget for
base URI expansion. Each nested escaped value that retains a relative
link counts toward that budget. It does not bound total filing size,
plain text, absolute links or all memory used by the parser.

## 0.1.0-alpha.5 dependency

Use this exact version when it is available in your registry.

```toml
[dependencies]
xbrlkit-inline = "=0.1.0-alpha.5"
```

## Existing alpha.4 applications

Pinning the alpha.4 scanner alone can select alpha.5 report types and
break compilation. Keep a verified all-alpha.4 application lockfile and
build with `--locked`. See the [upgrade guide](https://github.com/EffortlessMetrics/xbrlkit/blob/ab80aa924e1947e23b8b08e4f192a79789302bf9/docs/how-to/alpha5-migration.md).

See [xbrlkit](https://github.com/EffortlessMetrics/xbrlkit) for more.
