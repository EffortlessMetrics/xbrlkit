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

## Published alpha.4 dependency

```toml
[dependencies]
xbrlkit-inline = "=0.1.0-alpha.4"
```

See [xbrlkit](https://github.com/EffortlessMetrics/xbrlkit) for more.
